# underhub goals

GitHub on the desktop web, in the terminal: nothing should need a browser if
GitHub's API can do it. `[x]` works on GitHub. `[~]` reading works on GitHub; the changes it makes
match GitHub's API description but were not sent for real yet. `[ ]` open.

## Rules
- One window, one way of moving: pages like the web's, back and forward, every
  github.com link opens here.
- Every action of a page is in its menu (`.`): no key has to be remembered.
- Pages seen before show at once from the disk, then refresh.
- The token goes to api.github.com only and is never shown or written.
- What deletes or cannot be undone asks first.
- Pictures (faces, READMEs, image files) through underlay.
- Idle costs nothing: no redraws, no polling but the inbox's.

## 0. Like github.com
- [x] Header with search, new, issues, pull requests, repositories, inbox, face
- [x] Repository tabs with counts; branch picker, go to file, Code button
- [x] File table with last commits, README box, About beside it
- [x] Lists with their filter menus; sidebars of issues and pull requests
- [x] Settings, Security, Insights and Actions with their menus at the left
- [x] Buttons can be clicked; every button of a page has its action (crawl test)
- [x] GitHub's words, colours and icons; plain icons and terminal colours too

## 1. Around
- [x] Home: what needs you, recent repositories, activity feed
- [~] Inbox: unread, all, participating; read, done, unsubscribe; count in the bar
- [x] Go anywhere (`/`): address, owner/repo, #number, known repositories
- [x] Back, forward, tabs, mouse, copy link, open in browser
- [x] Explore: trending, topics
## 2. Search
- [x] Everything at once (code apart: GitHub needs up to 10 s for it); repositories, people, organizations, issues, pull
      requests, code, commits, discussions, topics; GitHub's own filters
## 3. Repositories
- [~] Your repositories page: sort, filter, create, private/public/fork/archived
- [x] Overview: README with pictures, files, about, languages, counts
- [x] Files: tree, file with colours, line links, raw, Markdown, pictures
- [~] Edit, create, delete, upload a file with a commit
- [~] Branches and tags: list, switch, create, delete; compare
- [~] Commits, one commit with its diff, comments, blame, file history
- [~] Star, watch, fork, clone, sync a fork
- [x] Stargazers, watchers, forks, contributors
- [x] Wiki
- [x] Insights with the menu and charts of the web
- [x] READMEs: SVGs, badges, centred and floating pictures, tables, playing GIFs and SVGs
## 4. Issues
- [~] Lists with filters, yours everywhere; one issue with its timeline
- [~] New (templates), comment, edit, delete, react, close with reason, reopen
- [~] Labels, assignees, milestone, lock, pin, transfer
- [~] Labels and milestones pages
## 5. Pull requests
- [~] Conversation, commits, checks, files with diff
- [~] Review: line comments, replies, resolve, approve, request changes
- [~] Merge (merge, squash, rebase), auto-merge, update branch, draft, ready
- [~] New pull request, reviewers, edit, base branch, delete branch, checkout
## 6. Actions
- [~] Runs, jobs, steps, logs; re-run, failed only, cancel; artifacts
- [~] Workflows: run by hand, enable, disable
## 7. Releases and packages
- [~] List, one release, download, create, edit, delete, upload; packages
## 8. Discussions, projects, gists
- [~] Discussions: list, read, comment, reply, answer, create
- [~] Projects: list, items by status, move an item
- [~] Gists: list, read, create, edit, delete, star, comment
## 9. People and organizations
- [~] Profile: face, contribution graph, pinned, README, repositories, stars
- [~] Followers, following; follow, block; organization people and teams
- [~] Your profile, keys, emails
## 10. Repository settings
- [~] Name, description, topics, features, visibility, archive, transfer, delete
- [~] Collaborators, webhooks, deploy keys, secrets, variables, branch rules, Pages
- [~] Security: Dependabot, code scanning, secret scanning alerts, advisories
## 11. The app
- [x] Every action's request checked against GitHub's API description
      (`cargo test crawl`, tools/check-requests.py: 261 pages, 4337 requests)
- [x] Reading tried on a real account
- [ ] Changes tried for real in a throwaway repository
- [ ] Projects, packages and account keys seen with a token that may (the scopes
      `project`, `read:packages`, `admin:public_key`)
- [x] README with pictures, install script, CI

## Known gaps
- Who starred or watches some big repositories: GitHub refuses the list.
- A picture cannot be attached to a comment (GitHub has no API for it).
- A menu hides the whole picture it lies over.
- Actions metrics are counted from the latest 200 runs: GitHub has no API for its own.
- An SVG that moves without end plays for 30 seconds.
- Alerts of code and secret scanning were only seen empty or refused.

## Not possible through the API
Billing, Marketplace checkout, sign-up, two-factor settings, account deletion,
Copilot chat, the codespace editor: these open in the browser with `o`.
