# Issue tracker: GitLab

Issues live on `gitlab.futo.org/futo-notes/futo-notes` (project id **488**); use `glab`. Reads work
unauthenticated (public project); labels `needs-triage`, `needs-info`, `ready-for-agent`,
`ready-for-human`, `wontfix` mean what they say. Commands below were checked with glab 1.114.0.

## `glab` gotchas that cost real time

- **A write failing `Unauthenticated.` is a per-machine setup gap**, and `glab mr create` hides it behind
  a generic checklist (reads succeed without credentials, so the CLI looks logged in). Re-run via
  `glab api` to see the real answer. glab needs `glab auth login --hostname gitlab.futo.org` or
  `GITLAB_TOKEN`; a token exported only from `~/.zshrc` does not exist in a non-interactive agent
  shell. Alternatives: `curl` with `PRIVATE-TOKEN`, or `git push -o merge_request.create
  -o merge_request.target=main -o merge_request.title=...` (needs no token, but only works when the
  push updates a ref).
- **Run from inside the checkout or set `GITLAB_HOST=gitlab.futo.org`** (`glab api --hostname` for API
  calls): outside a checkout glab targets `gitlab.com` and returns a `401` that looks like a bad token.
  `issue view`/`mr view` accept no `--hostname`.
- **Uploads need `--form file=@x`, not `-F`** (`-F` is JSON `--field` on `glab api`; the API says
  `file is invalid`). Output format on `issue`/`mr` is `-F json`; `glab api` has no `--jq`.
- **`glab api --input file.json` needs `--header 'Content-Type: application/json'`** or GitLab returns 415.
  Adding fields flips the default method to POST: pass `--method GET` explicitly.
- **`glab pipeline view` needs a TTY.** Use `just ci-wait <pipeline-id|sha|branch> --json` or
  `glab ci get --pipeline-id N --output json`. MRs get no pipeline.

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

`--input -` also takes the JSON on stdin. `projects/488` and `projects/futo-notes%2Ffuto-notes` both
resolve; a path-lookup 404 alone does not prove bad credentials.

## Native child items

An existing issue becomes a native child by converting it to a Task and setting its parent through
GraphQL (`glab work-items update` has no parent flag): `glab api --hostname gitlab.futo.org --method
POST graphql --header 'Content-Type: application/json' --input request.json`.

- Global IDs are built from the REST `id`, never `iid`. Use the Task type id from the parent's
  `allowedChildTypes`; do not move a child from another parent unasked.
- `workItemConvert(input: {id, workItemTypeId})` preserves id and number; `workItemTypeUpdate` edits the
  type definition and is not conversion. Then `workItemUpdate` with `hierarchyWidget: {parentId}`.
- Read with top-level `workItem(id:)`, not `project.workItem`; verify via the parent's
  `WorkItemWidgetHierarchy.children(first: 100)` with `pageInfo`, and check both GraphQL `errors` and
  the mutation's `errors`.
- Hierarchy works here though native blocking links return a license error; keep `Blocked by:` lines.

## Assigning a work item to a person (`/justin`, `/mason`)

`/justin` and `/mason` differ only in the assignee. `--assignee` takes the GitLab username; the Zulip id
is for the notify step.

| Person           | GitLab username | Zulip user_id |
| ---------------- | --------------- | ------------- |
| Justin Fowler    | `justin`        | `1557`        |
| Mason Abbruzzese | `mason`         | `3633`        |

**1. Search first**, two or three keywords (`glab issue list --all --search "<kw>"`; `--all` covers
closed; there is no `--state`). Assign a live match rather than minting a duplicate; a closed match is
often groundwork, not the feature.

**2. A request from the GitHub mirror** (`futo-org/futo-notes`): read it with `gh issue view <n> --repo
futo-org/futo-notes --json number,title,state,body,author,comments`; the reporter's follow-ups carry
the requirement, bodies are often empty, and plain `--comments` omits the body.

**3. Write the description.** Whatever the requester dictated goes in verbatim, first, above a
`---`. Below it, a short **Context** block earns its place when you can name: the upstream link, the
current behavior with the file or `docs/spec/<area>.md:<line>` that sets it, and any constraint the
implementer must not trip over (ADR-0001's engine-owned list order, M2's filename-is-the-title, a
field that does not exist yet). Flag an open design question; do not answer it for them.

**4. Create and assign in one call** (`glab issue create ... --assignee <username> --yes`), then
confirm `assignees[]` via `glab api projects/488/issues/<iid>` (the `/-/work_items/<iid>` URL's number).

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
