//! Signing in with a company account, from Active Directory or any other directory that speaks LDAP.
//!
//! Project Hub never sees or keeps anyone's company password. It passes it to the directory, which says
//! whether it is right. An administrator sets this up on the Admin page.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use ldap3::{LdapConnAsync, LdapConnSettings, Scope, SearchEntry, SearchOptions, ldap_escape};
use rusqlite::{Connection, params};
use rustls::{ClientConfig, RootCertStore};
use serde::{Deserialize, Serialize};

use crate::error::{Result, internal};
use crate::{App, db, git};

const WAIT: Duration = Duration::from_secs(10);
/// Active Directory sets this bit of `userAccountControl` when an account is turned off.
const TURNED_OFF: i64 = 2;
/// Says that a name and password don't match.
const WRONG_PASSWORD: u32 = 49;
const NO_SUCH_PLACE: u32 = 32;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub is_on: bool,
    /// Such as ldaps://dc1.example.com. With ldap:// the connection is made private after it opens.
    pub address: String,
    /// The certificate authority to trust, when the directory doesn't use a public one.
    pub certificate: String,
    /// Sends passwords without any protection. Only for directories that can't do better.
    pub is_insecure: bool,
    /// The account that Project Hub looks people up with. Empty if the directory lets anyone look.
    pub reader: String,
    pub reader_password: String,
    /// The part of the directory that people are in, such as OU=Staff,DC=example,DC=com.
    pub base: String,
    /// Only people in this group can sign in. Empty for everyone.
    pub group: String,
    /// Whether people get an account here the first time they sign in.
    pub adds_people: bool,
}

/// Someone in the directory.
#[derive(Debug)]
pub struct Entry {
    /// Stays the same when someone's name or email address changes.
    pub id: String,
    pub name: String,
    pub email: String,
    dn: String,
    is_off: bool,
}

/// Why the directory didn't let someone in.
#[derive(Debug)]
pub enum Refusal {
    /// The name or the password is wrong, or they aren't allowed in.
    Wrong,
    /// Something is wrong with the directory or with our settings. The reason is for an administrator.
    Broken(String),
}

impl From<ldap3::LdapError> for Refusal {
    fn from(cause: ldap3::LdapError) -> Self {
        use ldap3::LdapError;
        Refusal::Broken(match cause {
            LdapError::LdapResult { result } if result.rc == NO_SUCH_PLACE => {
                "There is no such place in the directory. Check where people are.".into()
            }
            LdapError::LdapResult { result } => {
                let detail = if result.text.is_empty() { String::new() } else { format!(": {}", result.text) };
                format!("The directory answered with error {}{detail}", result.rc)
            }
            LdapError::Timeout { .. } => "The directory took too long to answer.".into(),
            LdapError::Io { source } if source.to_string().contains("certificate") => {
                "The directory's certificate isn't trusted. Add the certificate authority that made it.".into()
            }
            LdapError::Io { .. } => "Project Hub couldn't reach the directory.".into(),
            other => format!("Project Hub couldn't talk to the directory: {other}"),
        })
    }
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let saved: Option<String> = db::value(db, "SELECT value FROM settings WHERE name = 'directory'", [])?;
    saved.map(|text| serde_json::from_str(&text).map_err(internal)).transpose().map(Option::unwrap_or_default)
}

/// The settings, if signing in with a company account is turned on.
pub fn if_on(db: &Connection) -> Result<Option<Settings>> {
    Ok(Some(settings(db)?).filter(|settings| settings.is_on))
}

/// How to find someone in the directory.
pub enum Who<'a> {
    /// Their email address or username.
    Name(&'a str),
    /// The `id` of their entry.
    Id(&'a str),
}

impl Who<'_> {
    fn filter(&self) -> String {
        match self {
            Who::Name(name) => {
                let name = ldap_escape(name.trim());
                format!("(|(mail={name})(userPrincipalName={name})(sAMAccountName={name})(uid={name}))")
            }
            Who::Id(id) => match id.split_once(':').unwrap_or_default() {
                // Already written the way a search needs it.
                ("objectGUID", id) => format!("(objectGUID={id})"),
                ("entryUUID", id) => format!("(entryUUID={})", ldap_escape(id)),
                (_, dn) => format!("(entryDN={})", ldap_escape(dn)),
            },
        }
    }
}

/// Finds someone, and asks the directory whether their password is right.
pub async fn sign_in(settings: &Settings, who: Who<'_>, password: &str) -> std::result::Result<Entry, Refusal> {
    // A directory takes an empty password to mean "let me look around", and says yes to it.
    if password.is_empty() || matches!(who, Who::Name(name) if name.trim().is_empty()) {
        return Err(Refusal::Wrong);
    }
    let found = look_up(settings, &who.filter()).await?;
    // If two people match, we can't tell whose password it should be.
    let [entry] = <[Entry; 1]>::try_from(found).map_err(|_| Refusal::Wrong)?;
    if entry.is_off {
        return Err(Refusal::Wrong);
    }
    let mut ldap = connect(settings).await?;
    let answer = ldap.with_timeout(WAIT).simple_bind(&entry.dn, password).await?;
    let _ = ldap.unbind().await;
    match answer.rc {
        0 => Ok(entry),
        WRONG_PASSWORD => Err(Refusal::Wrong),
        _ => Err(answer.success().err().map_or(Refusal::Wrong, Refusal::from)),
    }
}

/// Checks the settings by looking people up, and says how many it found.
pub async fn test(settings: &Settings) -> std::result::Result<usize, Refusal> {
    Ok(look_up(settings, "(|(mail=*)(userPrincipalName=*)(uid=*))").await?.len())
}

async fn connect(settings: &Settings) -> std::result::Result<ldap3::Ldap, Refusal> {
    let is_private_later = settings.address.starts_with("ldap://") && !settings.is_insecure;
    let options = LdapConnSettings::new()
        .set_conn_timeout(WAIT)
        .set_starttls(is_private_later)
        .set_config(Arc::new(trust(&settings.certificate).map_err(Refusal::Broken)?));
    let (connection, ldap) = LdapConnAsync::with_settings(options, &settings.address).await?;
    tokio::spawn(async move {
        // Each request reports its own problems.
        let _ = connection.drive().await;
    });
    Ok(ldap)
}

fn trust(certificate: &str) -> std::result::Result<ClientConfig, String> {
    let mut roots = RootCertStore::empty();
    if certificate.is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    } else {
        for one in git::certificates(certificate)? {
            let unreadable = |_| "That certificate can't be read.".to_owned();
            roots.add(one.der().to_vec().into()).map_err(unreadable)?;
        }
    }
    // The rest of the program uses this one too, and it builds without extra tools.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    let builder = builder.map_err(|cause| cause.to_string())?;
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

async fn look_up(settings: &Settings, filter: &str) -> std::result::Result<Vec<Entry>, Refusal> {
    let mut ldap = connect(settings).await?;
    if !settings.reader.is_empty() {
        let answer = ldap.with_timeout(WAIT).simple_bind(&settings.reader, &settings.reader_password).await?;
        if answer.rc == WRONG_PASSWORD {
            return Err(Refusal::Broken(
                "The directory didn't accept the account that Project Hub looks people up with.".into(),
            ));
        }
        answer.success()?;
    }
    let group = match settings.group.as_str() {
        "" => String::new(),
        group => format!("(memberOf={})", ldap_escape(group)),
    };
    let filter = format!("(&(|(objectClass=person)(objectClass=posixAccount)){group}{filter})");
    let wanted = ["mail", "userPrincipalName", "displayName", "cn", "entryUUID", "objectGUID", "userAccountControl"];
    // A few thousand is plenty to show that the settings work. Signing in only ever finds one.
    let options = SearchOptions::new().sizelimit(5000);
    let found = ldap
        .with_search_options(options)
        .with_timeout(WAIT)
        .search(&settings.base, Scope::Subtree, &filter, wanted)
        .await?;
    let _ = ldap.unbind().await;
    // 4 means there were more people than we asked for.
    let entries = if found.1.rc == 4 { found.0 } else { found.success()?.0 };
    Ok(entries
        .into_iter()
        .filter(|entry| !entry.is_ref() && !entry.is_intermediate())
        .map(SearchEntry::construct)
        .map(read_entry)
        .collect())
}

fn read_entry(entry: SearchEntry) -> Entry {
    // Directories don't agree on whether names have capitals.
    let text = |wanted: &str| {
        let found = entry.attrs.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted));
        found
            .and_then(|(_, values)| values.first())
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    // Active Directory's ids are bytes that now and then happen to be readable as text, so look in both places.
    let bytes = entry.bin_attrs.get("objectGUID").and_then(|values| values.first().cloned());
    let readable = entry.attrs.get("objectGUID").and_then(|values| values.first()).map(|text| text.as_bytes().to_vec());
    let id = match (text("entryUUID"), bytes.or(readable)) {
        (Some(id), _) => format!("entryUUID:{id}"),
        (None, Some(guid)) => {
            format!("objectGUID:{}", guid.iter().map(|byte| format!("\\{byte:02x}")).collect::<String>())
        }
        (None, None) => format!("dn:{}", entry.dn),
    };
    let email = text("mail").or_else(|| text("userPrincipalName")).unwrap_or_default();
    let control: i64 = text("userAccountControl").and_then(|number| number.parse().ok()).unwrap_or(0);
    Entry {
        name: text("displayName").or_else(|| text("cn")).unwrap_or_else(|| email.clone()),
        is_off: control & TURNED_OFF != 0,
        dn: entry.dn,
        id,
        email,
    }
}

/// Finds out every hour whether anyone has left, so that a sign-in from last week doesn't outlive their account.
pub async fn keep_checking(app: App) {
    loop {
        if let Err(problem) = check_everyone(&app).await {
            eprintln!("error: could not check who is still in the directory: {problem}");
        }
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    }
}

/// Looks up everyone who signs in with a company account, apart from the few whose directory gives them no
/// lasting id to look for. Nothing changes if the directory can't be reached.
pub async fn check_everyone(app: &App) -> std::result::Result<(), String> {
    let (settings, people) = {
        let db = app.read();
        let Some(settings) = if_on(&db).map_err(|problem| problem.message)? else { return Ok(()) };
        let people = db
            .prepare("SELECT id, directory_id FROM users WHERE is_active AND directory_id <> '' AND directory_id NOT LIKE 'dn:%'")
            .and_then(|mut find| find.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect())
            .map_err(|cause| cause.to_string())?;
        let people: Vec<(i64, String)> = people;
        (settings, people)
    };
    let mut still_here = HashSet::new();
    for some in people.chunks(100) {
        let filters: String = some.iter().map(|(_, id)| Who::Id(id).filter()).collect();
        match look_up(&settings, &format!("(|{filters})")).await {
            Ok(found) => still_here.extend(found.into_iter().filter(|entry| !entry.is_off).map(|entry| entry.id)),
            Err(Refusal::Broken(problem)) => return Err(problem),
            Err(Refusal::Wrong) => {}
        }
    }
    let app = app.clone();
    tokio::task::spawn_blocking(move || -> rusqlite::Result<()> {
        let db = app.db();
        // A mistake in the settings, or in the directory's groups, must never leave nobody to put it right.
        let is_gone = |id: i64| people.iter().any(|(other, entry)| *other == id && !still_here.contains(entry));
        let admins: Vec<i64> = db
            .prepare("SELECT id FROM users WHERE is_admin AND is_active AND password_hash <> ''")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let keep = if admins.iter().all(|id| is_gone(*id)) { admins } else { Vec::new() };
        if !keep.is_empty() {
            eprintln!("error: no administrator was found in the directory, so they can all still sign in");
        }
        for (id, directory_id) in &people {
            let is_gone = !still_here.contains(directory_id) && !keep.contains(id);
            db.execute("UPDATE users SET is_gone = ? WHERE id = ? AND is_gone <> ?1", params![is_gone, id])?;
        }
        Ok(())
    })
    .await
    .map_err(|cause| cause.to_string())?
    .map_err(|cause| cause.to_string())
}
