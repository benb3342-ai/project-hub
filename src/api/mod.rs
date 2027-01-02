//! The JSON API. The web interface uses only what is listed here.

mod access;
mod accounts;
mod admin;
mod all_projects;
mod attachments;
mod audit;
mod backups;
mod baselines;
pub mod bin;
mod budget;
mod capacity;
mod checklists;
mod comments;
mod copy;
mod critical_path;
mod dependencies;
mod details;
mod directory;
mod earned_value;
mod estimate_costs;
mod estimate_versions;
mod estimates;
mod export;
mod fields;
mod flow;
mod git;
mod goals;
mod holidays;
mod home;
mod import;
mod items;
mod levelling;
mod links;
mod mail;
mod moves;
pub mod notifications;
mod overview;
mod page_comments;
mod page_drafts;
mod page_templates;
mod pages;
mod panels;
mod poker;
mod progress;
mod project_templates;
mod projects;
mod put_away;
mod releases;
pub mod repeats;
mod requests;
mod retrospectives;
mod risks;
mod roadmap;
mod rules;
mod safe;
mod search;
mod sent_weeks;
pub mod sprint_routines;
mod sprints;
mod status_reports;
mod templates;
mod time_reports;
mod timeline;
mod timers;
mod timesheet;
mod transfer;
mod two_step;
mod types;
mod views;
mod votes;
mod what_if;
mod workload;

pub use items::{History, apply_changes, move_by_itself};

use axum::Router;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use serde_json::Value;

use crate::auth::{User, remember_viewer};
use crate::calendar::parse_date;
use crate::error::{AppError, Result, invalid, not_found};
use crate::{App, web};

pub fn router(app: App) -> Router {
    let api = Router::new()
        // Signing in
        .route("/status", get(accounts::status))
        .route("/setup", post(accounts::setup))
        .route("/login", post(accounts::login))
        .route("/logout", post(accounts::logout))
        .route("/me", get(accounts::me))
        .route("/me/password", post(accounts::change_password))
        .route("/me/two-step", post(two_step::start))
        .route("/me/two-step/on", post(two_step::turn_on))
        .route("/me/two-step/off", post(two_step::turn_off))
        .route("/me/two-step/codes", post(two_step::new_codes))
        .route("/me/email", put(mail::choose_news))
        .route("/me/sign-ins", get(access::list_sign_ins).delete(access::end_other_sign_ins))
        .route("/me/sign-ins/{id}", delete(access::end_sign_in))
        .route("/me/tokens", get(access::list_tokens).post(access::create_token))
        .route("/me/tokens/{id}", delete(access::delete_token))
        // The whole installation
        .route("/audit", get(audit::list))
        .route("/admin/directory", get(directory::get).put(directory::update))
        .route("/admin/mail", get(mail::get).put(mail::update))
        .route("/admin/mail/test", post(mail::send_test))
        .route("/audit/export", get(audit::export))
        .route("/users", get(accounts::list_users).post(accounts::create_user))
        .route("/users/{id}", patch(accounts::update_user))
        .route("/skills", get(admin::list_skills).post(admin::create_skill))
        .route("/skills/{id}", patch(admin::update_skill).delete(admin::delete_skill))
        .route("/skills/{id}/rates/{day}", put(admin::set_rates).delete(admin::delete_rates))
        .route("/settings", get(admin::settings).patch(admin::update_settings))
        .route("/holidays", get(holidays::list).post(holidays::create))
        .route("/holidays/bank", post(holidays::add_bank_holidays))
        .route("/holidays/{id}", delete(holidays::delete))
        .route("/library", get(estimates::list_library).post(estimates::add_to_library))
        .route("/library/{id}", patch(estimates::update_library).delete(estimates::delete_from_library))
        .route("/admin/backup", get(backups::download_new))
        .route("/admin/backups", get(backups::get).patch(backups::update).post(backups::create))
        .route("/admin/backups/{name}", get(backups::download))
        .route("/home", get(home::home))
        .route("/search", get(search::search))
        // The inbox
        .route("/notifications", get(notifications::list))
        .route("/notifications/count", get(notifications::count))
        .route("/notifications/read", post(notifications::mark_read))
        .route("/items/{id}/follow", put(notifications::follow_item).delete(notifications::unfollow_item))
        .route("/pages/{id}/follow", put(notifications::follow_page).delete(notifications::unfollow_page))
        // Projects
        .route("/projects", get(projects::list).post(projects::create))
        .route("/projects/put-away", get(put_away::list))
        .route("/projects/{id}/archive", put(put_away::archive))
        .route("/projects/{id}/delete", post(put_away::delete))
        .route("/projects/{id}/restore", post(put_away::restore))
        .route("/projects/{id}/links", post(overview::add_link))
        .route("/project-links/{id}", put(overview::change_link).delete(overview::delete_link))
        .route("/project-templates", get(project_templates::list))
        .route("/project-templates/{id}", delete(project_templates::delete))
        .route("/projects/{id}/save-as-template", post(project_templates::create))
        // Reading a project uses its key (WEB); everything else uses its number.
        .route("/projects/{id}", get(projects::get_by_key).patch(projects::update))
        .route("/projects/{id}/members/{user_id}", put(projects::set_member).delete(projects::remove_member))
        .route("/projects/{id}/states", post(projects::create_state))
        .route("/projects/{id}/labels", post(projects::create_label))
        .route("/projects/{id}/teams", post(projects::create_team))
        .route("/projects/{id}/sprints", post(sprints::create))
        .route("/projects/{id}/items", get(items::list).post(items::create))
        .route("/projects/{id}/items/change", post(items::update_many))
        // Spreadsheets
        .route("/projects/{id}/items/export", post(export::items))
        .route("/projects/{id}/time/export", post(export::time))
        .route("/projects/{id}/estimates/export", get(export::estimates))
        .route("/estimates/{id}/export", get(export::estimate))
        .route("/projects/{id}/import", post(import::import).layer(DefaultBodyLimit::max(import::MAX_SIZE)))
        .route("/projects/{id}/views", post(views::create))
        .route("/views/{id}", patch(views::update).delete(views::delete))
        .route("/states/{id}", patch(projects::update_state).delete(projects::delete_state))
        .route("/labels/{id}", patch(projects::update_label).delete(projects::delete_label))
        .route("/teams/{id}", patch(projects::update_team).delete(projects::delete_team))
        // A project's own types of work and fields
        .route("/projects/{id}/types", post(types::create))
        .route("/types/{id}", patch(types::update).delete(types::delete))
        .route("/projects/{id}/fields", post(fields::create))
        .route("/fields/{id}", patch(fields::update).delete(fields::delete))
        .route("/fields/{id}/options", post(fields::add_options))
        .route("/field-options/{id}", patch(fields::update_option).delete(fields::delete_option))
        // Templates and repeating work
        .route("/projects/{id}/templates", post(templates::create))
        .route("/projects/{id}/rules", get(rules::list).post(rules::create))
        .route("/rules/{id}", put(rules::update).patch(rules::pause).delete(rules::delete))
        .route("/templates/{id}", get(templates::get).patch(templates::update).delete(templates::delete))
        .route("/projects/{id}/repeats", get(repeats::list).post(repeats::create))
        .route("/repeats/{id}", patch(repeats::update).delete(repeats::delete))
        // Releases, modules and goals
        .route("/projects/{id}/releases", post(releases::create_release))
        .route(
            "/releases/{id}",
            get(releases::get_release).patch(releases::update_release).delete(releases::delete_release),
        )
        .route("/releases/{id}/ship", post(releases::ship))
        .route("/projects/{id}/modules", post(releases::create_module))
        .route("/modules/{id}", put(releases::update_module).delete(releases::delete_module))
        .route("/goals", get(goals::list).post(goals::create))
        .route("/goals/{id}", get(goals::get).put(goals::update).delete(goals::delete))
        .route("/goal-measures/{id}", put(goals::set_measure))
        .route("/goals/{id}/items/{item}", put(goals::link).delete(goals::unlink))
        // The roadmap, and risks
        .route("/roadmap", get(roadmap::get))
        .route("/initiatives", post(roadmap::create))
        .route("/initiatives/{id}", put(roadmap::update).delete(roadmap::delete))
        .route("/items/{id}/initiative", put(roadmap::place))
        .route("/projects/{id}/risks", get(risks::list).post(risks::create))
        .route("/projects/{id}/risks/export", get(risks::export))
        .route("/risks/{id}", patch(risks::update).delete(risks::delete))
        .route("/risks/{id}/items/{item}", put(risks::link).delete(risks::unlink))
        // Sprints
        .route("/sprints/{id}", patch(sprints::update).delete(sprints::delete))
        .route("/sprints/{id}/start", post(sprints::start))
        .route("/sprints/{id}/complete", post(sprints::complete))
        .route("/sprints/{id}/burndown", get(sprints::burndown))
        .route("/sprints/{id}/report", get(sprints::report))
        .route("/projects/{id}/velocity", get(sprints::velocity))
        // Dashboards, and charts of how work moves
        .route("/projects/{id}/panels", post(panels::create))
        .route("/panels/{id}", patch(panels::update).delete(panels::delete))
        .route("/panels/{id}/move", post(panels::move_panel))
        .route("/projects/{id}/flow", get(flow::flow))
        .route("/projects/{id}/times", get(flow::times))
        // Who has time, and retrospectives
        .route("/projects/{id}/capacity", get(capacity::get))
        .route("/projects/{id}/days-off", post(capacity::add_days_off))
        .route("/projects/{id}/days-off/{day_off_id}", delete(capacity::delete_days_off))
        .route("/teams/{id}/sprint-routine", put(sprint_routines::set).delete(sprint_routines::stop))
        .route("/teams/{id}/poker", get(poker::get).put(poker::start).delete(poker::stop))
        .route("/teams/{id}/poker/card", put(poker::pick))
        .route("/teams/{id}/poker/show", post(poker::show))
        .route("/teams/{id}/members/{user_id}", patch(capacity::set_time_share))
        .route("/sprints/{id}/retrospective", get(retrospectives::get).post(retrospectives::add_card))
        .route("/retro-cards/{id}", patch(retrospectives::update_card).delete(retrospectives::delete_card))
        .route("/retro-cards/{id}/item", post(retrospectives::create_item))
        // Work items
        .route("/items/by-key/{key}", get(items::get_by_key))
        .route("/items/{id}", patch(items::update).delete(items::delete))
        .route("/items/{id}/move", post(items::move_item))
        .route("/items/{id}/vote", put(votes::add).delete(votes::remove))
        .route("/items/{id}/copy", post(copy::copy))
        .route("/items/{id}/transfer", post(transfer::transfer))
        .route("/checklist-lines/{id}", patch(checklists::update).delete(checklists::delete))
        .route("/items/{id}/links/{kind}/{other}", put(links::add).delete(links::remove))
        .route("/items/{id}/comments", post(comments::create))
        .route("/comments/{id}", patch(comments::update).delete(comments::delete))
        .route("/comments/{id}/reactions", post(comments::react))
        .route(
            "/items/{id}/attachments",
            post(attachments::upload_to_item).layer(DefaultBodyLimit::max(attachments::MAX_SIZE)),
        )
        .route("/attachments/{id}", get(attachments::download).delete(attachments::delete))
        .route("/attachments/{id}/picture", get(attachments::picture))
        .route("/items/{id}/time", post(timeline::record_time))
        .route("/items/{id}/time/{day}", put(timesheet::set_hours))
        .route("/time/{id}", delete(timeline::delete_time))
        .route("/timer", get(timers::get).delete(timers::discard))
        .route("/timer/stop", post(timers::stop))
        .route("/items/{id}/timer", put(timers::start))
        // Each person's week, whoever approves it, and time added up
        .route("/timesheet/{day}/send", put(sent_weeks::send).delete(sent_weeks::take_back))
        .route("/sent-weeks", get(sent_weeks::list))
        .route("/sent-weeks/count", get(sent_weeks::count))
        .route("/sent-weeks/{person}/{day}", get(sent_weeks::get).post(sent_weeks::decide))
        .route("/timesheet", get(timesheet::get))
        .route("/time-report", get(time_reports::get))
        .route("/time-report/export", get(time_reports::export))
        .route("/time-report/entries/export", get(time_reports::export_entries))
        .route("/time-report/people", get(time_reports::people))
        // Timeline
        .route("/projects/{id}/timeline", get(timeline::get))
        .route("/projects/{id}/schedule", post(timeline::schedule))
        .route("/projects/{id}/workload", get(workload::get))
        .route("/projects/{id}/milestones", post(timeline::create_milestone))
        .route("/milestones/{id}", patch(timeline::update_milestone).delete(timeline::delete_milestone))
        .route("/projects/{id}/status-reports", get(status_reports::list).post(status_reports::create))
        .route(
            "/status-reports/{id}",
            get(status_reports::get).patch(status_reports::update).delete(status_reports::delete),
        )
        .route("/projects/{id}/baselines", post(baselines::create))
        .route("/projects/{id}/what-if-plans", post(what_if::create))
        .route("/projects/{id}/level", post(levelling::level))
        .route("/what-if-plans/{id}", delete(what_if::delete))
        .route("/what-if-plans/{id}/apply", post(what_if::apply))
        .route("/what-if-plans/{id}/items/{item}", put(what_if::move_item).delete(what_if::put_back))
        .route("/baselines/{id}", get(baselines::compare).delete(baselines::delete))
        .route("/timeline", get(all_projects::timeline))
        .route("/items/{id}/waits-for/{other}", put(dependencies::add).delete(dependencies::remove))
        // SAFe planning
        .route("/projects/{id}/planning", get(safe::get))
        .route("/projects/{id}/intervals", post(safe::create_interval))
        .route("/intervals/{id}", patch(safe::update_interval).delete(safe::delete_interval))
        .route("/intervals/{id}/sprints", post(safe::add_team_sprints))
        .route("/intervals/{id}/objectives", post(safe::create_objective))
        .route("/objectives/{id}", patch(safe::update_objective).delete(safe::delete_objective))
        // Wiki
        .route("/projects/{id}/pages", get(pages::list).post(pages::create))
        .route("/pages/{id}", get(pages::get).patch(pages::update).delete(pages::delete))
        .route("/pages/{id}/draft", put(page_drafts::save).delete(page_drafts::delete))
        .route("/pages/{id}/move", post(pages::move_page))
        .route("/pages/{id}/comments", post(page_comments::create))
        .route("/page-comments/{id}", patch(page_comments::update).delete(page_comments::delete))
        .route("/page-comments/{id}/reactions", post(comments::react_to_page_comment))
        .route("/projects/{id}/page-templates", get(page_templates::list).post(page_templates::create))
        .route("/page-templates/{id}", patch(page_templates::update).delete(page_templates::delete))
        .route("/pages/{id}/versions/{version}", get(pages::get_version))
        .route(
            "/pages/{id}/attachments",
            post(attachments::upload_to_page).layer(DefaultBodyLimit::max(attachments::MAX_SIZE)),
        )
        // Estimates
        .route("/projects/{id}/estimates", get(estimates::list).post(estimates::create))
        .route("/estimates/{id}", get(estimates::get).patch(estimates::update).delete(estimates::delete))
        .route("/estimates/{id}/lines", post(estimates::add_line))
        .route("/estimates/{id}/costs", post(estimate_costs::add))
        .route("/estimate-costs/{id}", patch(estimate_costs::update).delete(estimate_costs::delete))
        .route("/estimates/{id}/versions", get(estimate_versions::list).post(estimate_versions::create))
        .route("/estimate-versions/{id}", get(estimate_versions::get).delete(estimate_versions::delete))
        .route("/estimates/{id}/budget", get(budget::get))
        .route("/estimates/{id}/earned-value", get(earned_value::get))
        .route("/estimate-lines/{id}/expected", put(budget::set_expected_hours))
        .route("/estimate-costs/{id}/settled", put(budget::set_settled))
        .route("/estimates/{id}/spending", post(budget::add_spending))
        .route("/spending/{id}", delete(budget::delete_spending))
        .route("/estimates/{id}/approve", post(estimates::approve))
        .route("/estimates/{id}/reopen", post(estimates::reopen))
        .route("/estimates/{id}/refresh-rates", post(estimates::refresh_rates))
        .route("/estimates/{id}/create-items", post(estimates::create_items))
        .route("/estimate-lines/{id}", patch(estimates::update_line).delete(estimates::delete_line))
        // The bin
        .route("/projects/{id}/bin", get(bin::list))
        .route("/bin/{kind}/{id}/restore", post(bin::restore))
        .route("/bin/{kind}/{id}", delete(bin::delete))
        // Asking a project for work. The ones with a token work without signing in, if the project allows it.
        .route("/projects/{id}/request-form", get(requests::get_form).put(requests::set_form))
        .route("/projects/{id}/request-form/address", post(requests::change_address))
        .route("/projects/{id}/requests", get(requests::list))
        .route("/requests/{id}/accept", post(requests::accept))
        .route("/requests/{id}/decline", post(requests::decline))
        .route("/ask/{token}", get(requests::show).post(requests::ask))
        .route("/asked/{token}", get(requests::progress))
        // Git
        .route("/git-servers", get(git::list_servers).post(git::create_server))
        .route("/git-servers/{id}", patch(git::update_server).delete(git::delete_server))
        .route("/projects/{id}/repositories", get(git::list).post(git::create))
        .route("/repositories/{id}", patch(git::update).delete(git::delete))
        .route("/repositories/{id}/check", post(git::check))
        .route("/items/{id}/branch", post(git::create_branch))
        .fallback(|| async { not_found("That address") })
        .layer(middleware::from_fn(remember_viewer))
        .layer(middleware::from_fn_with_state(app.clone(), save_in_background));

    Router::new()
        .nest("/api", api)
        .fallback(web::serve)
        .layer(middleware::from_fn(web::security_headers))
        .with_state(app)
}

/// Tidies text someone typed, and checks it isn't empty or too long.
fn required_text(value: &str, what: &str, max_length: usize) -> Result<String> {
    let text = value.trim();
    if text.is_empty() {
        return Err(invalid(format!("{what} can't be empty.")));
    }
    if text.chars().count() > max_length {
        return Err(invalid(format!("{what} can be at most {max_length} characters.")));
    }
    Ok(text.to_owned())
}

/// Reads an optional date in the form 2027-01-31. An empty value means no date.
fn optional_date(value: &Value) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) if text.is_empty() => Ok(None),
        Value::String(text) if parse_date(text).is_some() => Ok(Some(text.clone())),
        _ => Err(invalid("Dates must look like 2027-01-31.")),
    }
}

/// Checks a number someone typed, such as hours or a quantity.
fn amount(value: f64, what: &str) -> Result<f64> {
    if (0.0..=100_000.0).contains(&value) {
        Ok(value)
    } else {
        Err(invalid(format!("{what} must be a number, 0 or more.")))
    }
}

fn check_date_order(start: Option<&str>, end: Option<&str>) -> Result<()> {
    match (start, end) {
        (Some(start), Some(end)) if start > end => Err(invalid("The start date must be before the end date.")),
        _ => Ok(()),
    }
}

/// Gives each save a thread of its own, because it may wait for a slow disk.
/// Only for people who are signed in, so strangers can't use up the threads.
async fn save_in_background(State(app): State<App>, request: Request, next: Next) -> Response {
    let (mut parts, body) = request.into_parts();
    let is_save = parts.method != Method::GET && User::from_request_parts(&mut parts, &app).await.is_ok();
    let request = Request::from_parts(parts, body);
    if !is_save {
        return next.run(request).await;
    }
    let runtime = tokio::runtime::Handle::current();
    in_background(move || runtime.block_on(next.run(request))).await.unwrap_or_else(IntoResponse::into_response)
}

/// Runs slow work, such as password hashing, without holding up other requests.
async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|cause| -> AppError { crate::error::internal(cause) })
}
