# Using Project Hub from your own scripts

Everything you can do on the screens, a script can do too, by asking the same addresses for the same things. Your script acts as you: it can see and change what you can, and its changes carry your name.

## Get started

1. Open your account page and choose **New access token**. Copy it somewhere safe, because it is only shown once.
2. Send the token with every request, in a heading called `Authorization`.

On Linux or a Mac:

```sh
curl https://your-server/api/projects -H "Authorization: Bearer YOUR-TOKEN"
```

In PowerShell on Windows:

```powershell
$headers = @{ Authorization = "Bearer YOUR-TOKEN" }
Invoke-RestMethod https://your-server/api/projects -Headers $headers
```

To change something, send JSON:

```sh
curl https://your-server/api/projects/1/items \
  -H "Authorization: Bearer YOUR-TOKEN" -H "Content-Type: application/json" \
  -d '{"title": "Patch the firewall", "type": "task", "due_date": "2027-03-01"}'
```

```powershell
$work = @{ title = "Patch the firewall"; type = "task"; due_date = "2027-03-01" } | ConvertTo-Json
Invoke-RestMethod https://your-server/api/projects/1/items -Method Post -Headers $headers -ContentType "application/json" -Body $work
```

## How it behaves

- Answers are JSON. Something that worked answers `200`.
- Anything else comes with a sentence in `error` that says what was wrong, such as `{"error": "The title can't be empty."}`.
- `401` means the token doesn't work, `403` that you aren't allowed, `404` that it doesn't exist or you can't see it, `409` that something is in the way, and `422` that what you sent isn't right.
- Dates look like `2027-01-31`. Times are in UTC and look like `2027-01-31T09:30:00Z`.
- Most addresses use numbers, the `id` in an answer. Two use the short names that people see: `/projects/WEB` and `/items/by-key/WEB-12`.
- To change something, send only the fields that should change. Send `null` to empty one.

A token can't change your password, your other tokens or how you sign in. It can't change settings for the whole installation either, even if you are an administrator.

## Projects

| | Address | What it does |
| --- | --- | --- |
| GET | `/api/projects` | Lists your projects |
| GET | `/api/projects/WEB` | One project, with its columns (`states`), people (`members`), labels, teams, sprints and fields. Look up ids here |
| POST | `/api/projects` | Creates one. Send `name` and `key` |
| PATCH | `/api/projects/1` | Changes its `name` or `description` |

## Work items

| | Address | What it does |
| --- | --- | --- |
| GET | `/api/projects/1/items` | Lists the work. Add `?q=firewall` to search |
| GET | `/api/items/by-key/WEB-12` | One item, with its comments, files and history |
| POST | `/api/projects/1/items` | Creates one. Only `title` is needed |
| PATCH | `/api/items/34` | Changes one |
| DELETE | `/api/items/34` | Puts one in the bin |
| POST | `/api/projects/1/items/change` | Changes several. Send `item_ids` and `changes`, and `add_label_ids` or `remove_label_ids` for labels |
| POST | `/api/items/34/comments` | Comments. Send `body`, and `parent_id` to reply to another comment |
| PUT | `/api/items/34/vote` | Votes for it. DELETE takes your vote back |
| PUT | `/api/items/34/waits-for/12` | Makes item 34 wait for item 12. Send `kind` (`finish_start`, `start_start` or `finish_finish`) and `gap` in working days, or nothing. DELETE stops it |
| GET | `/api/timeline` | The dated work in every project you can open, and what waits for what |
| POST | `/api/items/34/time` | Records time. Send `day`, `hours` and `note` |
| POST | `/api/items/34/attachments?name=plan.pdf` | Attaches a file. Send the file itself as the body |

The fields you can send for a work item:

| Field | What goes in it |
| --- | --- |
| `title`, `description` | Text. The description can use Markdown |
| `type` | `epic`, `feature`, `story`, `bug` or `task` |
| `state_id` | The column |
| `assignee_id` | A person |
| `helper_ids` | A list of other people working on it, such as `[2, 6]` |
| `is_private` | True to hide it from everyone but the people working on it, whoever created it and admins |
| `reader_ids` | A list of other people who can see it while it is private |
| `priority` | `urgent`, `high`, `medium`, `low` or `none` |
| `parent_id` | The item it is inside |
| `sprint_id`, `team_id`, `skill_id` | From the project |
| `label_ids` | A list, such as `[3, 5]` |
| `start_date`, `due_date` | Dates |
| `points`, `hours` | Numbers |

## Wiki

| | Address | What it does |
| --- | --- | --- |
| GET | `/api/projects/1/pages` | Lists the pages. Add `?q=router` to search |
| GET | `/api/pages/7` | One page, with its text in `body` |
| POST | `/api/projects/1/pages` | Creates one. Send `title`, and `body` in Markdown |
| PATCH | `/api/pages/7` | Changes one. Send `title`, `body`, and the `version` you started from |

## Everything else

| | Address | What it does |
| --- | --- | --- |
| GET | `/api/me` | Who the token belongs to |
| GET | `/api/home` | Your work, and what happened lately |
| GET | `/api/search?q=firewall` | Searches every project |
| GET | `/api/notifications` | Your inbox |
| GET | `/api/time-report?from=2027-01-01&to=2027-01-31&rows=person` | Recorded hours, added up |
| GET | `/api/projects/1/estimates` | Lists the estimates |
| GET | `/api/projects/1/timeline` | Dates, milestones, and what waits for what |

The screens use these same addresses and many more. To find one that isn't listed here, open your browser's developer tools, choose Network, and do it on the screen. Those others can change between versions.

## Keep it safe

Anyone who has your token can do what it can do. Keep it out of shared files and code, choose **Only read** if that is enough, and delete it when you no longer need it. Every token stops working if an administrator stops you signing in or gives you a new password.
