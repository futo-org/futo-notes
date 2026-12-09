# Issue tracker: GitLab

Issues and PRDs for this repo live as GitLab issues on `gitlab.futo.org/futo-notes/futo-notes`. Use the [`glab`](https://gitlab.com/gitlab-org/cli) CLI for all operations.

This file is also the repo-side adapter for the third-party skills that talk about "the issue tracker" (see CONTRIBUTING.md → "Third-party skills"); the conventions below stand on their own whether or not those skills are installed.

## Conventions

- **Create an issue**: `glab issue create --title "..." --description "..."`. Use a heredoc for multi-line descriptions. Pass `--description -` to open an editor.
- **Read an issue**: `glab issue view <number> --comments`. Use `-F json` for machine-readable output.
- **List issues**: `glab issue list -F json` with appropriate `--label` filters.
- **Comment on an issue**: `glab issue note <number> --message "..."`. GitLab calls comments "notes".
- **Apply / remove labels**: `glab issue update <number> --label "..."` / `--unlabel "..."`. Multiple labels can be comma-separated or by repeating the flag.
- **Close**: `glab issue close <number>`. `glab issue close` does not accept a closing comment, so post the explanation first with `glab issue note <number> --message "..."`, then close.
- **Merge requests**: GitLab calls PRs "merge requests". Use `glab mr create`, `glab mr view`, `glab mr note`, etc. — the same shape as `gh pr ...` with `mr` in place of `pr` and `note`/`--message` in place of `comment`/`--body`.

Infer the repo from `git remote -v` — `glab` does this automatically when run inside a clone.

## `glab` gotchas that cost real time

Each of these produced an error message that named nothing useful, and each was
reported more than once.

- **A write that fails `Unauthenticated.` is a per-machine setup gap, and `glab mr
create` will not say so.** This project is public, so every _read_ succeeds with no
  credentials at all — the CLI looks authenticated right up to the first write. The
  write then prints a generic "ensure you are authenticated / merge requests are
  enabled / your role allows it" checklist plus a recovery file, hiding the API's
  actual answer. Re-run the same call through `glab api` to read it:

  ```bash
  glab api --hostname gitlab.futo.org --method POST \
    "projects/futo-notes%2Ffuto-notes/merge_requests" \
    -f source_branch=<branch> -f target_branch=main -f title="..."
  ```

  glab authenticates from a `gitlab.futo.org` entry in its own config file
  (`glab auth login --hostname gitlab.futo.org`, once per machine) or from
  `GITLAB_TOKEN` in the environment. Exporting that token from an _interactive_
  profile only is the usual trap: a non-interactive agent shell never sources
  `~/.zshrc`, so the command works by hand and fails under an agent. Two routes
  need neither — the REST API with the token passed explicitly:

  ```bash
  curl -sS --request POST --header "PRIVATE-TOKEN: $GITLAB_TOKEN" \
    --data source_branch=<branch> --data target_branch=main \
    --data title="Draft: ..." \
    "https://gitlab.futo.org/api/v4/projects/futo-notes%2Ffuto-notes/merge_requests"
  ```

  and git push options over SSH (`git push -u origin <branch>
-o merge_request.create -o merge_request.target=main -o merge_request.title=...`),
  which ride your git credentials. Push options are only transmitted when the push
  actually updates a ref, so an already-pushed branch needs a new commit first.

- **Run it from inside the checkout, or set the host.** `glab api` fills the
  endpoint's repo placeholders from _the repository of the current directory_, so
  run outside one it silently targets `gitlab.com` and returns `401`. That reads
  as "my token is broken" when the real problem is the host. Fix by running from
  the worktree, or being explicit:

  ```bash
  GITLAB_HOST=gitlab.futo.org glab api "projects/futo-notes%2Ffuto-notes"
  ```

  `glab api --hostname gitlab.futo.org` does the same per-invocation for API calls.
  `glab issue view` and `glab mr view` do not accept `--hostname`; use
  `GITLAB_HOST=gitlab.futo.org` with those commands. A bare `glab mr view`
  that "cannot recognize the repository" is the same root cause.

- **File uploads need `--form`, not `-F`.** `-F`/`--field` sends JSON, so
  `-F file=@path` reads the file into a JSON value rather than a multipart upload,
  and the API answers
  `400 {"error":"file is invalid"}` — never mentioning the flag. `--form` sends
  `multipart/form-data`, which is what an upload endpoint requires:

  ```bash
  glab api --form file=@screenshot.png "projects/488/uploads"
  ```

  Do not mix `--form` with `--field`, `--raw-field`, or `--input`.

- **JSON request files need an explicit media type.** With `glab api --input <file.json>`,
  add `--header 'Content-Type: application/json'`. The installed CLI does not infer the
  header from a raw input file; GitLab can reject the unchanged JSON body with HTTP415.

- **Output format is `-F json`, not `--json`.** `glab mr view --json iid,title`
  is rejected by the installed CLI. Use `glab mr view <n> -F json` (and
  `glab issue list -F json`). Note the overload: on `glab api`, `-F` means
  _field_; on `issue`/`mr` subcommands it means _output format_.

- **`glab api` has no `--jq` flag.** Some `mr`/`issue`/`ci` commands do have it;
  flags are not shared across subcommands. Pipe API JSON into `jq` (or save it
  and parse it with Python). Use `pipefail` so an API failure cannot become an
  empty successful result, and reject missing data rather than polling `null`:

  ```bash
  set -euo pipefail
  glab api --hostname gitlab.futo.org "projects/488/merge_requests/$mr_iid" \
    | jq -e '.detailed_merge_status // error("no merge status") | .'
  ```

  Set `mr_iid` to the merge request number first. Project **488** is
  `futo-notes/futo-notes` on this host. Numeric IDs also avoid project-path
  lookup differences between CLI versions and server routes.

- **`glab api graphql` turns any `__type`/`__schema` query into full introspection.** Even
  `{ __type(name: "WorkItem") { name } }` returns the whole schema (about 9 MB) as
  `data.__schema.types`, so a `jq` filter on `data.__type` finds nothing. Select the type
  from that array, e.g. `jq '.data.__schema.types[] | select(.name == "WorkItem")'`, and
  never print the response unfiltered. Queries without introspection fields return as
  written. Checked with `glab 1.131.0`, both `-f query=` and `--input`.

- **Pipeline `view` is an interactive terminal UI.** It requires a TTY even
  for a read. For scripts, use `glab ci get --pipeline-id "$pipeline_id" --output json`,
  `glab ci status`, or the REST API. To wait on a pipeline, use
  `just ci-wait <pipeline-id|sha|branch> --json`. A merge request's pipeline is not on
  its branch ref: wait on it by pipeline ID or head sha.

  `glab pipeline list` uses `--ref` on the installed CLI, not `--branch`;
  `glab ci get` and `glab ci status` do accept `--branch`. Check the specific
  subcommand's `--help` when working on another machine. A branch's latest
  pipeline can differ from an MR's head pipeline. To query a branch directly:

  ```bash
  set -euo pipefail
  glab api --hostname gitlab.futo.org --method GET projects/488/pipelines \
    -f "ref=$branch" -f per_page=1 \
    | jq -e '.[0] // error("No pipeline for ref") | {id, status, ref, web_url}'
  ```

  Set `branch` first. The explicit `--method GET` matters: adding fields to
  `glab api` otherwise changes its default method to POST. These command
  shapes were checked with `glab 1.114.0`; inspect local help before borrowing
  flags from another command or from `gh`.

- **Reads work unauthenticated; writes need a token the shell can see.** The
  project is public, so `glab issue list` and `glab api` GETs answer fine with
  no credentials — the CLI looks authenticated right up to the first write,
  which fails with `Unauthenticated.`. `glab mr create` does not even show that:
  it prints a generic "ensure you are authenticated / MRs are enabled / your
  role allows it" guess-list and writes a recover file. Two things make it
  concrete:

  ```bash
  glab auth status                                   # is there a host entry at all?
  [ -n "$GITLAB_TOKEN" ] || echo 'no token in this shell'
  ```

  A token exported only from an interactive `~/.zshrc` or `~/.bashrc` does not
  exist in a non-interactive agent shell, which is why the same command works
  in a terminal and fails under an agent. Repair it once with `glab auth login`
  (per machine, stored in the glab config), or drive the API directly:

  ```bash
  curl -sS --header "PRIVATE-TOKEN: $GITLAB_TOKEN" \
    --header 'Content-Type: application/json' --request POST \
    --data '{"source_branch":"my-branch","target_branch":"main","title":"Draft: ..."}' \
    "https://gitlab.futo.org/api/v4/projects/futo-notes%2Ffuto-notes/merge_requests"
  ```

  Git push options are the other route, and need no token at all because they
  ride the SSH push: `git push -u origin <branch> -o merge_request.create -o
merge_request.target=main -o merge_request.title='...'`. GitLab only reads
  them when the push actually updates a ref, so a branch that is already
  pushed needs a new commit before they take effect.

## Merge request descriptions from a file

`glab mr create --description` takes a string; it has no `--description-file` or
`--body-file` flag. For a reviewed Markdown body, build a JSON request with a
serializer and send it with `glab api --input`. This preserves newlines, quotes,
backticks, and dollar signs without putting the body through shell interpolation.
Set `source_branch` and `mr_title` first; the source branch must exist on the remote.

```bash
set -euo pipefail
mr_scratch=$(mktemp -d)
cat > "$mr_scratch/body.md" <<'MD'
Describe the concrete problem and resulting behavior here.

Verified: list the relevant commands and results.
MD
python3 - "$mr_scratch/body.md" "$mr_scratch/request.json" "$source_branch" "$mr_title" <<'PYTHON'
import json
from pathlib import Path
import sys

payload = {
    "source_branch": sys.argv[3],
    "target_branch": "main",
    "title": sys.argv[4],
    "description": Path(sys.argv[1]).read_text(),
}
Path(sys.argv[2]).write_text(json.dumps(payload))
PYTHON
glab api --hostname gitlab.futo.org --method POST projects/488/merge_requests \
  --header 'Content-Type: application/json' --input "$mr_scratch/request.json"
```

Keep the explicit JSON `Content-Type`: versions that omit it for raw `--input`
bodies return HTTP 415 from GitLab. `--input -` also accepts JSON through stdin,
such as Python `subprocess.run(..., input=json.dumps(payload), text=True)`.
Neither route needs a description/body-file flag on `mr create`. For a file field
in a JSON request, `--field description=@body.md` is another supported API shape;
it differs from multipart file uploads, which use `--form` as described above.

The numeric project endpoint bypasses path-based project lookup if that lookup
returns 404. Both `projects/488` and `projects/futo-notes%2Ffuto-notes` currently
resolve to this project; a historical path-lookup failure alone does not prove
the credentials or MR permissions are wrong.

## Merge requests as a triage surface

**MRs as a request surface: no.** _(Set to `yes` if this repo treats external merge requests as feature requests; `/triage` reads this flag.)_

When set to `yes`, MRs run through the same labels and states as issues, using the `glab mr` equivalents:

- **Read an MR**: `glab mr view <number> --comments` and `glab mr diff <number>` for the diff.
- **List external MRs for triage**: `glab mr list -F json`, then keep only MRs whose author is not a project member/owner (a contributor's MR, not a maintainer's in-flight work).
- **Comment / label / close**: `glab mr note`, `glab mr update --label`/`--unlabel`, `glab mr close`.

Unlike GitHub, GitLab numbers issues and MRs separately, so `#42` is unambiguous once you know which surface the maintainer means.

## When a skill says "publish to the issue tracker"

Create a GitLab issue.

## When a skill says "fetch the relevant ticket"

Run `glab issue view <number> --comments`.

## Native child items

When attaching existing issues beneath a parent, use the
[work-item hierarchy procedure](gitlab-work-item-hierarchy.md). This instance supports Task
children under an Issue, retaining their issue numbers after conversion. A license failure
for blocking links does not prevent child-item hierarchy. Keep dependency fallback text and
native parentage separate; verify the parent's children through GraphQL.

## Wayfinding operations

Used by `/wayfinder`, one of the optional third-party skills — it only loads once `just skills-link` has linked it, so treat this section as inert unless it did. The **map** is a single issue with **child** issues as tickets.

- **Map**: a single issue labeled `wayfinder:map`, holding the Notes / Decisions-so-far / Fog body. `glab issue create --label wayfinder:map`. (On GitLab tiers with native epics, an epic may hold the map instead; a labeled issue works everywhere.)
- **Child ticket**: an issue carrying `Part of #<map>` at the top of its description and labels `wayfinder:<type>` (`research`/`prototype`/`grilling`/`task`). Once claimed, the ticket is assigned to the driving dev.
- **Blocking**: GitLab's **native blocking link** — the canonical, UI-visible representation. Add it with the `/blocked_by #<n>` quick action, posted as a note (`glab issue note <child> --message "/blocked_by #<blocker>"`). Native blocking links are a Premium/Ultimate feature; on the free tier (or where unavailable) fall back to a `Blocked by: #<n>, #<n>` line at the top of the description. A ticket is unblocked when every blocker is closed.
- **Frontier query**: `glab issue list -F json` scoped to the map's children, drop any with an open blocker — a native `blocked_by` link to an open issue (`glab api projects/:id/issues/:iid/links`), or an open issue in the `Blocked by` line — or an assignee; first in map order wins.
- **Claim**: `glab issue update <n> --assignee @me` — the session's first write.
- **Resolve**: `glab issue note <n> --message "<answer>"`, then `glab issue close <n>`, then append a context pointer (gist + link) to the map's Decisions-so-far.

## Assigning a work item to a person (`/justin`, `/mason`)

The `/justin` and `/mason` skills are shortcuts for "turn this into a work item and put it on
someone's plate". They differ only in who the assignee is; the procedure below is the whole of it.

**People.** GitLab username is what `--assignee` takes; the Zulip id is for the notify step.

| Person           | GitLab username | Zulip user_id |
| ---------------- | --------------- | ------------- |
| Justin Fowler    | `justin`        | `1557`        |
| Mason Abbruzzese | `mason`         | `3633`        |

**1. Check for an existing work item first.** Two or three keyword searches, not one — this CLI has
no `--state` flag, and `--all` is what covers closed items too:

```bash
glab issue list --all --search "<keyword>"
```

A live match means assign that one (`glab issue update <n> --assignee <username>`) and say so, rather
than minting a near-duplicate. A _closed_ match is often the groundwork rather than the feature —
read it before deciding.

**2. If the ask came from the public GitHub mirror, read it.** Feature requests arrive at
`futo-org/futo-notes` on GitHub, and the reporter's own follow-up comments usually carry the real
requirement:

```bash
gh issue view <n> --repo futo-org/futo-notes --json number,title,state,body,author,comments
```

Bodies are often empty and the title is the entire request — `--comments` on the plain view prints
comments _without_ the body, so ask for the JSON fields.

**3. Write the description.** Whatever the requester dictated goes in verbatim, first, above a
`---`. Below it, a short **Context** block earns its place when you can name: the upstream link, the
current behavior with the file or `docs/spec/<area>.md:<line>` that sets it, and any constraint the
implementer must not trip over (ADR-0001's engine-owned list order, M2's filename-is-the-title, a
field that does not exist yet). Flag an open design question; do not answer it for them.

**4. Create and assign in one call**, then verify the assignee actually landed:

```bash
glab issue create --title "..." --description "..." --assignee <username> --yes
glab api "projects/futo-notes%2Ffuto-notes/issues/<iid>"   # confirm assignees[]
```

`glab` prints a `/-/work_items/<iid>` URL; that `<iid>` is the same number the issue API takes.

**5. Do not add labels unless asked.** `ready-for-agent` is a claim surface — `/ticket-wave` grabs
those tickets and implements them — so putting it on an item you just assigned to a human sets up a
collision.

**6. Notify on Zulip with the bare URL.** Skip this when the assignee is the person running the
session; a self-DM is noise.

```bash
source ~/.zshrc >/dev/null 2>&1
curl -sSX POST "https://zulip.futo.org/api/v1/messages" \
  -u "justin@futo.org:$ZULIP_API_KEY" \
  --data-urlencode 'type=direct' \
  --data-urlencode 'to=[<zulip user_id>]' \
  --data-urlencode 'content=https://gitlab.futo.org/futo-notes/futo-notes/-/work_items/<iid>'
```

Bare means bare: the URL alone unfurls in Zulip with the title, so a covering sentence is
redundant unless the requester asked for one.
