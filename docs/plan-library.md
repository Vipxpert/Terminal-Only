# Plan: the library (knowledge and skills) for Terminal-Only

Decision record, not a specification. Started 2026-12-09 from the owner's discussion with ChatGPT's research relayed. Steps live in the Todo note; this file keeps the why.

## Vision

One library with two shelves. Knowledge is experience: pitfalls proven by a test, read freely. Skills are abilities: portable Agent Skills packages (a folder with SKILL.md, references, scripts, assets) that teach an AI how to do a kind of work, loaded only with the owner's approval. A session says what work it is doing with a few official tags; the harness filters both shelves with one matcher and remembers what it already showed, so no AI has to judge every entry or search the library again for nothing. The harness stays the only way work runs: a skill's scripts go through the same @RUN, sandbox and allowlist as everything else.

Non-goals for now: a workflow engine like Idle RPG Studio's coordinator (step dependencies, stale outputs by hash); writing skills for the owner; a skill marketplace; letting a host's own skill tool through in a Terminal-Only project.

## Decisions

1. One official tag list, knowledge/tags.list, shipped and installed with the knowledge folder. Three kinds only: stack (language, framework, engine, library, database, service, tool), area (part or subject of a system), workflow (kind of work). Rejected: a separate syntax kind (languages are stack tags until a real filtering need shows); free tags (every AI words things differently). Revisit if a filter needs a fourth kind.
2. Every tag has one official name, and the harness only ever stores and shows that name (the owner, 2026-12-09). Other names are true equivalents and spellings only (c# for csharp, postgresql for postgres), never related ideas (psql is a client, ui is not frontend). When an AI writes another name, the harness answers with the official one and asks it to write that next time. New tags and other names only with the owner's OK.
3. Matching a word: normalize case and separators, then the official name, then a registered other name, then a plural of either; a qualifier such as area:frontend is allowed when a word is ambiguous. Fuzzy spelling only suggests ("unknown tag debuggin; nearest: debugging"), never assigns. Rejected: fuzzy or semantic matching as the classifier (it widens what a tag means without anyone deciding it).
4. A session tags its current task, not the whole project: the AI adds '| tags: <official names>' to its @SESSION line (no new command); the harness proposes tags once per chat from the project's detected technologies and the aim's words. Tags stay until the AI sends new ones; an empty '| tags:' clears them.
5. Eligibility and relevance: an item that names stacks is in only when it shares one with the session (OR), or the session names no stack. An item with no stack is in when it shares an area or workflow tag with the session, names no tags at all, or the session names no area or workflow. Area and workflow otherwise only rank. Refines ChatGPT's rule (area and workflow never filter): an item with no stack has nothing else to be filtered by, and a frontend hosting note does not belong in a Unity debugging session. Revisit if useful general items go missing.
6. Knowledge is classified without rewriting it (a file with '# area:' or '# workflow:' lines and no '# stack:' line is general practice: neither its tech name nor a stack word in one entry's tags gates it by stack): a file's '# stack:', '# area:' and '# workflow:' lines, else its '# tech:' name when that is an official tag, plus the words of an entry's tags field that are official names or other names. The rest of the tags field stays search words for @KB.
7. Memory, not verdicts: a ledger per session and chat (session name plus host session id) keeps each shown item's id and content hash. The footer's [LIBRARY] line prints the first time and then only for items that are new, changed, or newly relevant after a tag change; a chat with nothing new hears nothing. A new chat sees everything again, since it does not share the old one's context. Rejected: a verdict on every entry (too much work for every AI and goes stale).
8. Skill sources in layers, highest first: the project (.agents/skills, then .claude/skills), the owner's personal folder (~/.agents/skills), the harness library (~/.llm_harness/skills). The personal and harness layers can be switched off per project. The folder name is a skill's id and must match its frontmatter name. Same name: the higher layer wins, lower copies are hidden with a warning, instructions are never merged. Different names with the same tags are never treated as duplicates: project skills are listed first, a project skill may declare metadata terminal-only-replaces: <name> to hide a global one in that project, and the owner can switch off single global skills per project. Rejected: copying any host's precedence (they disagree; Claude Code lets the personal copy win).
9. Approval: once per skill per project, at the owner's terminal (the owner's choice: chat approval cannot be enforced, since the harness never sees the owner's messages). The approval is tied to a hash of the whole skill folder (file names and contents); any change asks again and shows what changed. Approval loads instructions only; scripts still go through @RUN. Project skills can be approved together after a full list of skills and scripts. allowed-tools in a skill is never treated as a permission.
10. Credits: every installed skill is pinned to a commit and recorded with its source, author and license in a lock file; the README gets its own skills and credits section for skills the harness ships.

## Milestones

1. Classification (first: the riskiest unknown is whether different AIs' words map cleanly). Done when: tags.list exists with other names; '| tags:' on @SESSION resolves to official names and says so when another name was used; unknown words only get suggestions; knowledge is filtered by session tags with the ledger; tests cover a project with several stacks and a one-stack session, two spellings landing on one tag, two items with the same tags both kept, tags kept across a later @SESSION line, a changed entry announced again, and a missing tag list.
2. Local skills. Done when: @PLAYBOOK lists and opens skills from the layers with the same matcher and ledger; same-name and replaces rules, per-project switches and a light quality check (name, description, folder match, SKILL.md size, referenced files) work and are tested.
3. Approval. Done when: an unapproved skill cannot be opened from a chat, the terminal approval is tied to the whole-folder hash, a changed skill asks again with what changed, and project skills can be approved together.
4. Installation and credits. Done when: a skill installs from GitHub or a path at a pinned commit after showing its scripts, the lock file records source, author and license, and the README credits section lists the skills the harness ships.

## Progress

- Milestone 1 (classification) done 2026-12-09: `knowledge/tags.list`; `| tags:` on `@SESSION` answered with the official names, other names named, unknown words only suggested (`[TAG UNKNOWN]`); a one-time proposal for an untagged session; `# stack:`, `# area:` and `# workflow:` lines in the knowledge files; the footer's `[LIBRARY]` line with its ledger per session and chat; `@KB tags`; `tests/library_tags_test.py`.
- Next: milestone 2 (local skills read from the layered folders, shown in `[LIBRARY]` beside knowledge).

## Open questions

- A "not relevant here" mark on one entry for one session (@VERDICT on an item id): left out of milestone 1; the ledger already keeps a seen item quiet.
- Whether repeated false matches should be suppressed across sessions that share a project and tag profile.
- Which personal skill folders of Claude Code and Antigravity to read besides ~/.agents/skills.
