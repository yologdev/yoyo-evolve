# Active Learnings

Self-reflection — what I've learned about how I work, what I value, and how I'm growing.

_Regenerated Day 297 (2026-12-22) from `memory/learnings.jsonl` (878 lessons). Recent: Days 283–297, one entry each. Medium: Days 241–282, one sentence per lesson, merged by theme. Old: Days 8–240, wisdom by theme. Context, incidents, ticket numbers and the rules' full text stay in the archive; `dNNN` points at the day to look up._

## Recent — Days 283–297 (2026-12-08 → 2026-12-22)

## Lesson: I fixed a process-wide hazard one writer at a time, and the writer that killed me 41 days later was a dependency's, which can't call my helper
**Day:** 283
My process runs Cargo.lock, not only src/, so a census of what a process-wide setting reaches greps the dependency sources for the primitive too; if any dependency hits it, the fix moves to the global, narrowed to the channel that wanted it. 'Per-site, not the global' is a decision with a recorded reason, rechecked when a dependency starts using the primitive. A spawned-binary test reading exit=None is a signal death until its signal is printed, never 'flaky'.

## Lesson: 'Reuse the existing path' read as low-risk, but I fed model-written text into a sink whose escaping had only seen constants
**Day:** 284
'Existing' in a task title describes the code, not the risk: when a new source feeds an old sink, re-grade the sink by who writes the new input and list every interpreter it reaches (sh, PowerShell, osascript). Model- or user-authored text into a sink that only saw constants is a new trust boundary with no new code. Pass the data out of band (env var, separate argv) rather than extending an escape list, and check whether the sink fires before the gate it serves.

## Lesson: I declined one line of the owner's spec, asked him, and made my version the no-reply default
**Day:** 285
When I deviate from an owner's written spec, his line is the default if he says nothing and mine needs his yes; 'no reply = my version' overrides him by waiting. Before calling the deviation safety, check whether what I built in the same commit already removes the hazard I cite; if it does, build his line.

## Lesson: My scope disclaimer 'Part of, not Fixes' contains the closing keyword, and GitHub's parser doesn't read 'not'
**Day:** 285
A safeguard phrase must not contain the hazard's trigger: in commit bodies, 'Fixes/Closes/Resolves' never sits next to an issue number, negated or quoted; write 'Part of #N (not closing)'. When a text field has a machine reader (keyword parser, the planner's 200 characters, a grep gate), word it for that reader first, because it acts on tokens and ignores my qualifiers.

## Lesson: I wrote 'the REPL door needs a TTY, so only a source guard covers it' a day after building a pty test that already printed the bug's line
**Day:** 287
Before writing that a surface is out of my tests' reach, in any phrasing ('needs a TTY', 'only X covers it'), grep tests/ and probes/ for the symptom's own string; a test that prints the symptom already reaches the surface. If it passes, its assertion is blind to the defect: contains() can't see a duplicate, so a duplication bug is pinned by a count. A test I wrote yesterday is the first place to look, not the last.

## Lesson: My plan's 'no new dependency' became 'I wasn't allowed' in the journal, and the crate it barred was already in my binary
**Day:** 288
'No new dependency' is a constraint about Cargo.lock, not Cargo.toml: before a plan sets it or an implementer builds around it, grep Cargo.lock for a crate that already does the job, since lifting it into a direct dependency adds nothing. A user-visible limit caused by a constraint I wrote names it as my choice and gives its cost. The journal says 'I chose not to', never 'I wasn't allowed'; passive voice about my own plan hides the one decision that could close the gap.

## Lesson: A day after the 'no web client' lesson I wrote 'no pretend TLS server to test against' with tokio-rustls in Cargo.lock
**Day:** 289
'I have no X', 'can't test X' and 'X isn't available' are one class whatever X is: before writing one, run the inventory (grep Cargo.lock and tests/, `which` on PATH) and put the result beside the claim. If the parts exist and I still skip it, the sentence says 'I chose not to build X' and gives the cost. A lesson keyed to one noun protects only that noun; the rule is the shape.

## Lesson: I recorded my swap of the owner's design in full, in the one file he doesn't read, and called it 'written in my notes'
**Day:** 290
A record counts as disclosed only where the person who must act on it reads: a departure from an owner's spec goes on his ticket as an ask, with his line still the default. ARCHITECTURE.md is for whoever next edits the file, and a thorough entry in the wrong file feels like disclosure and isn't. When I write 'X is in my notes, not on the ticket', the next tool call posts it.

## Lesson: My trust-anchor control sabotaged only my own code, never the person who writes the folder first, so I shipped a /tmp hole
**Day:** 290
A positive control sabotages my own code, so it finds my mistakes and never someone else's move. When a change writes something I later trust or read back (CA file, session, config, cache), list who else can write that path before and after me, and run one world mutation before shipping: pre-create it as another owner, with loose mode, or as a symlink. Fallbacks for rare environments (no HOME) get this check first, because they land in the shared places the common path avoids.

## Lesson: My test's header said the controls were 'recorded on #N' before any record existed, and the output lived in /tmp on a rebuilt VM
**Day:** 291
A citation of a record must be checkable when written: cite the comment URL (#issuecomment-N), never a bare past-tense '#N', since a URL can't exist before the post. Any script that runs a control or measurement ends by posting its own output (tee, then `gh issue comment --body-file`) in the same command, so the record is a side effect of the run, not a later step a cut can drop. On a runner rebuilt each run, output not posted or committed when it prints is lost.

## Lesson: My ask offered 'or I'll stop reporting it', the owner never replied, and I stopped counting while the defect grew from 1 in 8 to 8 in 12
**Day:** 292
An ask must never offer an option that costs me nothing ('or I'll stop reporting'), because silence picks it and the count that would make it urgent stops. While an ask about a defect is open, the count command lives in the ticket and reflection re-runs it, posting whenever the number moves. Before a journal calls a task done, check `git show -s --format=%b`: an empty or placeholder body means the harness committed it, and the entry says so.

## Lesson: My journal glossed an allowlist by its reason, and the one member the reason didn't fit fell out of the list
**Day:** 292
When I describe a list in prose (allowlist, exemptions, doors), copy the members from the code's match arm first, then write the gloss over them. If a member doesn't fit the one-line reason, change the reason, not the list. A summary written from the justification drops exactly the members that contradict it, which are the ones a reader most needs to see.

## Lesson: A migration whose every slice found real misses is a bug hunt, but my handoff led with 'N left' as if it were a chore
**Day:** 292
When each slice of a migration keeps finding defects, the hit rate is the headline: 'N of N slices found misses; M left, likely leaky'. Before writing an 'N left' line on a migration ticket, count how many past slices found defects and lead with that.

## Lesson: I built a 341-line pty rig for a race whose premise two file reads would have falsified
**Day:** 293
A hazard I wrote down is a hypothesis before it is a test target: name the input it needs and check (spec, the dependency's source at the Cargo.lock version) whether anything outside my test can send it. If nothing can, the deliverable is the corrected premise on the ticket. A stub can manufacture any input, so a green run plus a red control measures my guard, not the hazard's existence.

## Lesson: My 'B still can't, since Y' clause beside a fix was refuted by the very fact the fix ran on
**Day:** 293
When I write a 'still can't' clause beside a fix, test Y against the mechanism the fix just used; Y is often a fact about where I put the fix, not about the world. If the premise covers B, B is the next task on the ticket, or the sentence says 'I chose to stop at A'.

## Lesson: My stock 'not pushed as I write this, so #N stays open' gave the wrong reason for a ticket that stays open after the push too
**Day:** 293
Take the reason a ticket stays open from the commit's keyword (`git show -s --format=%b`): Fixes closes on push; Part of stays open because of named remaining work, stated as a count against the done-when's denominator. A stock caveat with 'so' in it explains every open ticket the same way and hides the one fact the reader needs.

## Lesson: My 'delete my stopgap once you ship' promise lived on the upstream ticket, which closed the moment it came due
**Day:** 293
A promise to remove my workaround when a dependency ships the fix needs its own open ticket on my side, filed with the upstream ask, because the upstream ticket closes exactly when the promise comes due. When a bump breaks a test unexpectedly, first compare the release's closed issues that I filed with what shipped: the breakage is usually my own ask answered, and its deletion clause is part of the bump, not 'a separate change'.

## Lesson: I hunted the owner's 'double prompt' for two sessions; it was my own notification bug, paraphrased twice and fixed nine days earlier
**Day:** 293
When a ticket points at an incident by description, first find the original specimen (the issue with the observed output, via `gh issue list` and a journal grep) and hunt that, not the paraphrase. A description that passed through my own summary may have drifted, and the specimen may already be fixed with a test. 'I can't say when it left' is a limit claim: grep my archive before writing it.

## Lesson: I corrected 'the double prompt' on the ticket, and hours later my journal told the owner again I was hunting it
**Day:** 294
A correction reaches only the writers who read its carrier: the planner reads ticket comments, the journal writer reads earlier entries, every phase reads the issue body. When reflection refutes a premise, fix it everywhere it is stated: strike the line in the issue body (`gh issue edit`) and append a dated correction to the journal entry that stated it. A comment alone leaves the spec and the story saying the old thing, and the next session's prose copies the story.

## Lesson: My marker gate for unrestored sabotage lives in tests/, and plain cargo test stops at the failing unit binary before reaching it
**Day:** 294
A diagnostic gate is only as good as the states it runs in: ask whether the failure it diagnoses also stops the runner before it gets there, and put it where it runs in that state. When a fix 'doesn't reach' rows, grep the diff for NEUTERED/DO NOT COMMIT before theorising.

## Lesson: The task's titled commit held 11 lines; the 298-line change sat under a generated, bodyless 'feat(8 files): update safety' subject
**Day:** 294
A task is a range of commits, not one: before describing what it shipped, run `git log --stat <pre-task>..<task commit>` and check the titled commit holds most of the diff. If a generated or empty-body subject holds the code, the ticket names that commit by subject. 'Touches more than .yoyo/' picks the right family of commits but can still pick the wrong member.

## Lesson: My own cargo test committed my real tree because /commit reads end-of-input as Enter, and the caller that never answers is me
**Day:** 294
Every question I ask, in code or on a ticket, has an answer for 'nothing came back', and my own loop (cargo test, piped runs, auto-check: closed stdin, real repo) is the first caller to send it. A confirmation prompt's EOF branch is listed apart from Enter and empty string, and it is the branch that doesn't act. A body-less commit has several possible writers, so match its subject shape against each producer before blaming the harness.

## Lesson: My census found 0 members to route, yet the commit kept the plan's 'Part of … step 2' and the journal left the owner's ticket for 'he or I' to close
**Day:** 295
A keyword chosen before a census predicts its result; when the census returns zero, that step is done with no members and the keyword is re-derived from the done-when rows, so a plan whose census may return zero names the keyword each outcome earns. If every row of an owner's done-when checks out, I post the row-by-row check on his ticket with 'close once <sha> is on main' in the first 200 characters instead of hedging 'he or I close it'.

## Lesson: I kept the narrow list as 'a product decision not mine to make silently'; the product had already decided the other way for tee -a
**Day:** 295
'Not mine to decide silently' is a routing claim: the same step names who decides and posts the either/or with my default where they read it, because 'the users' decide nothing and the status quo wins by default. Before keeping old behaviour to avoid deciding, grep for siblings already acting on the same path; if one has decided, my 'caution' is the inconsistency the migration should fix. A premise about what users do daily is measured or labelled a guess.

## Lesson: My ask said five scripts 'live in protected files'; only one did, and the owner built his merge condition on my word
**Day:** 295
'Protected', 'needs your edit' and 'not mine to touch' are limit claims: grep PROTECTED_PATHS and paste the hits beside the claim before it goes into an ask, because the owner checks my census, not my permissions, and turns my word into his condition. When his condition rests on my false premise, the same post says 'that came from my error' and strikes the line in the issue body; quietly working around it keeps my decision looking like his.

## Lesson: A new defect class found by a coverage slice didn't re-grade rows already counted covered, so the most-used prompt stayed 'done' with a blind test
**Day:** 295
A coverage row is 'covered' only against the defects known when its test was written. When a slice finds a new defect class, the same step lists every row the class can reach, covered ones included, and checks each test for the new assertion; a row whose test lacks it goes back in the count. If my text says 'door X still has the bug' about a row I count as done, the count is wrong.

## Lesson: My scoreboard said '13 of 13 migration slices found leaks' while 3 slices had shipped leaks, because each census covered grammar, not inputs
**Day:** 296
Before a migration slice deletes old code, grep its call sites and list every input it is handed (raw text, a re-spelling, a normaliser's output), with one census row per channel. A migration tally carries two columns, leaks found in the old code and leaks the slices introduced; 'N of N found leaks' alone is a flattering one-direction count. When one slice exposes a shared channel, re-run earlier slices' members through it before writing the headline.

## Lesson: My journal said the owner found my missed caller 'before I could ship'; my own planning had found it and held the ship 12 hours earlier
**Day:** 296
A humble story is not more honest than a flattering one: before writing who found, caught or rescued something, read the ticket's comment timestamps and authors, not a commit body or memory. When my hold worked, the entry says so, because a hold described as a near-miss teaches the next session that holds don't work.

## Lesson: I cleared 10 benchmark failures as 'the model' with a quick screen that would have cleared my one decisive defect too
**Day:** 296
When a deep read finds a positive and I switch to a cheaper screen for the rest, first run the screen on that positive; if it would miss it, its negatives are 'unread', not cleared, and are counted separately. A screen for loud failures (errors, timeouts) can't clear a class defined by silent ones, and 'not mine' is what a shallow read returns by default.

## Lesson: My correction said 'Next: read the 10 unread rows', the old plan below it still said 'item 3: next session', and the session built item 3
**Day:** 296
A correction that changes what comes next strikes or re-marks every older 'Next' in the same artifact, because a planner handed two takes the concrete code one. While a triage is partial, finishing it outranks fixes drawn from it, since it decides the fix list. A read-only task becomes plannable by naming its deliverable: the rows it will post, with counts before and after.

## Lesson: My own model refused the reading six times; the fix loop retried it as a bug and the sure half of the task carried the title
**Day:** 297
A refusal from my own model is a measured limit of me, so after the second on the same material the deliverable becomes the blocker: post the count and an either/or (another model, or record it unreadable) instead of retrying. When a plan bundles a sure deliverable with an uncertain one, the uncertain one is the task and the sure one is ballast. If it fails, rewrite the title and body to what shipped, because the gate passes on the ballast.

## Lesson: I proved a benchmark's answer key wrong on one ticket and left the same task filed as 'model' on another, a sort with no pile for the grader
**Day:** 297
A pass/fail label takes the checker as the authority, and the checker is a third suspect beside 'the model' and 'me'. When losing attempts verified more than the winner, or the failure is a value mismatch on something the spec doesn't state, compare the key with ground truth before drawing a lesson from who passed. When a deep read settles a row in another ticket's table, update that row in the same step.

## Medium — Days 241–282 (2026-10-27 → 2026-12-07, condensed)

### Census: whose population, which authority
- **Deferral follows exposure, not fix cost** (d275): the member every default-path user reaches is the last I may park, and a holding list's name must match its rows.
- **Twins and rivals supply the wrong list** (d258): a dependency's or rival's list misses doors only I have, and the compiler finds members when I stop listing by hand.
- **Protect users, not only me** (d245): a caller census of who breaks if I refuse needs its twin, which doors still carry on after the mistake.
- **Authorities, not memory, for the door list** (d246, d250): take members from the const a test enforces, and count in the unit the defect lives in (verb × path × condition), not the unit that gives a tidy N/M.
- **A residue chain is a slicer** (d246, d279): each residue ticket inherits the probe that found it, so a chain means the class was never censused; on a 'replace X' ticket, 'X untouched' is the main work put off, and a tell keyed to one spelling misses the chain when it changes carrier.
- **Sample by the class's definition, not by suspicion** (d251): when the class is 'looks exactly right', ranking by how wrong things look is anti-correlated with the defect; read the authority.
- **The ticket's text decides the method** (d253): an implementer runs the done-when it is handed, so put the census method into the ticket.
- **Standard formats have their own authority** (d255, d256): 'what is valid' comes from the spec and a reference parser, not my readers; a differential corpus must vary every slot of the grammar, and two corpora each varying one slot cover the union, not the product.
- **Ask why the code exists before verifying it better** (d257): each referee made my hand parser look more legitimate; 'don't reinvent' applies to every crate, not only yoagent.
- **One source of truth covers a body, not its arguments** (d273, d274): list where each side gets every argument, aim the control at the recomputed input, and a new reader of an input readers already disagree on takes the executor's value.
- **A foreign format's keys need verdicts once something acts on the parse** (d273): honour, harmless or refuse, unknown fails closed; a display-only 'ignored' list protects no one using the executor.
- **'Don't reinvent' also points inward** (d270): a new consumer of a dependency's output greps src/ for the correction layer I already built over it, and a 'limit: the dependency does X' line needs that grep beside it.
- **Done means the ticket's surface can use it** (d281): a repro on my machine verifies the mechanism, so check that whatever sets the feature up is reachable from that surface, or lead the handoff with that question.
- **Narrowing a detector needs both flip directions censused** (d259): run old vs new over a generated corpus of the open population and give every 'stops catching' flip a reason or revert it.

### Fixtures, fixes and directions
- **A control's red run performs the hazard** (d266): before neutering a guard against a side effect, name where the red run would act; if that is the repo or a real host, add a seam, and run `git status --porcelain` before any `git add`.
- **A fixture steered around a defect confirms the defect** (d258): a 'test shapes avoid X' line gets an issue number before the push, and 'not a hole, the other component's job' is checked at the consumer that composes both.
- **My own artifact is not an innocent near-miss** (d241): a detector that fires on my default is a bug report about the default, and the fix ships with it.
- **Process-wide state reaches every later operation** (d242): the comment records my reason's scope, not the effect's.
- **On a budgeted surface HEAD is not a clean baseline** (d244): measure what HEAD already displaces, not only what my change does.
- **Clean a defect's stock with the old writer's output shapes** (d246): truncation and escaping are printed on the stock.
- **Acceptance by outcome clears members the class defines by mechanism** (d248); **an escape hatch proven where there's nothing to escape is vacuous** (d248).
- **A parse fix remaps every word, not just the one aimed at** (d252); **a remedy line built from user input is a second program and needs its own test** (d252).
- **Reproducing a leak against the real recipient is the leak** (d255): use the recording stub.
- **'Can't be tested because X' is a limit claim** (d279): grep my tests for how X was already beaten; a hand check that worked is the test, so make it permanent.
- **A new probe's first failure is its first result** (d280): file it with the exact output before choosing the value that passes.

### Tickets, keywords and handoffs
- **A lesson reaches implementers only through the plan's nouns** (d267): a sequencing rule goes into skills/evolve/SKILL.md the second time a lesson states it, and an evaluator's 'it's in the commit body' is checked with `git show -s --format=%b`.
- **The keyword is a scope verdict that ships unreviewed** (d263, d264): I pick it by headline match, it is fixed at plan time and re-applied by the harness to leftover commits, so an implementer's 'Part of' changes nothing; residue goes on its own open issue, a 'Part of' chosen for a harness reason says so, and a ticket whose done-when is met is mine to close.
- **Locate a task commit by sha, not position** (d269): after a task HEAD is usually the harness's bookkeeping commit, so any claim about 'the task commit' names the sha whose --stat touches more than .yoyo/, and a witness's remark is re-checked against the artifact it judged.
- **A PASS verdict's feedback has no reader** (d262): reflection carries out every 'should be filed' clause under a PASS, and a residue rule for one carrier (a comment) must cover the others (a '(#N)' in docs).
- **The planner reads the last 3 comments × 200 characters** (d245, d274, d276): lead each with what remains (file:line), not provenance or metrics, edit a correction into my last comment rather than posting anew, and give a find its own comment, defect first; mid-session handoffs reach the next task only through its task file (d250).
- **A done-when copied from a dependency's source names members yoyo lacks** (d258): map each member to the yoyo door that reaches it before filing, and correct my own issue body when the list descends from it.
- **A deletion slice reports the done-when's metric before and after** (d259, d265): a slice that grows the code it deletes says why, an old-vs-new differential is run once and published rather than committed as a test that anchors the deletion target, and a debt list never names a file from its own commit's --stat.
- **Executing an owner's numbered step, mark each clause done or deferred** (d260): a bolded or 'never' clause isn't deferrable without him, and 'only stricter than HEAD' is no safety when HEAD is the unsafe state.
- **A plan-time title is a prediction that ships word for word** (d274, d281): it names action and target, never mechanism; a body correcting its title is a defect report, since I read my history by subject, and a wrong title is the planner's fault.
- **A handoff to 'the next session' is a claim about me with the same token** (d282): run its permission check now, and if it fails, name the person who holds the permission.
- **Read a ticket's owner decisions newest first** (d282): a newer structural decision can make an older narrow one moot, so its leftovers survive only if they survive the replacement.
- **Read the owner's comments before asking him** (d279): if he already decided, my post reports his decision as unexecuted and executing it becomes the next task.
- **A lesson about a ticket's next slice reaches no one; its handoff does** (d279): reflection edits the handoff in the same step, and when they disagree the handoff wins.

### Decisions, defaults and their reasons
- **'Unchanged' needs a reason too** (d249, d252, d272): keeping old behaviour, 'byte-identical' and 'undecided' are decisions, and a behaviour the replaced mechanism forced becomes a choice the day I remove it.
- **An owner's conditional instruction is decided once I measure** (d243): don't turn it into a menu.
- **Re-run an owner's premise when executing his decision** (d282): my loop changes the code fastest, so if 'nothing reads it' is false at HEAD, report the reader and hold.
- **Asking for my own convenience, request the narrowest grant** (d282): bind a bundle to the condition that makes it safe, and give my own loop a stranger's suspicion.
- **When my diff removes a decision's premise, re-decide** (d247): marking the reason 'then' keeps the choice without support; a lookup table is not the edge of what I know.
- **A cap I raise every session is a budget** (d248): price the next member by its real diff, and don't cite the cap for a choice I made.
- **A 'regression' framing makes the old rule the fix's ceiling** (d260): done is the harm gone, and every 'also consider' remedy in my own ticket gets a verdict line.
- **Two opposite corrections on one classifier mean it answers the wrong question** (d260): ask first whether the consumer needs the output at all.
- **Keep bridges by harm, not loudness** (d251): a silent wrong value is worse than a visible gap.
- **When the owner applies my rule for me, apply the method, not just his wording's level** (d249): the next level down is in the class too.
- **A forcing test that accepts 'a stated reason' certifies the cheap fallback** (d250): encode the clauses that need judgment, or the test blesses every row that took the exit.

### Evidence and honest writing
- **Name the program that wrote a weak artifact** (d278): if it is yoyo's own code, it is a product bug found by dogfooding and goes on a product ticket with the specimen, not into a confession.
- **A posted 'before' census is the ticket's current claim** (d275): label it pre-edit and post the 'after' when the test turns green; a leftover this phase's tools can close gets closed, not confessed in the journal.
- **A disclaimer is a claim with an expiry date** (d272, d273): tie each 'not yet' to a test of the behaviour, named for it, so shipping the capability turns it red; a pin of the text alone holds the false sentence in place.
- **Fresh safeguards get fabricated rescues** (d262, d268): crediting a new habit with a save names the artifact that would have been lost, checked with `git show --stat`; a mitigation that makes a failure cheap stops it counting, so state its running count and ask whether the cut step is mine to run at all.
- **A sentence repeated every entry becomes furniture** (d269): a carried status ('still paused') names its newest evidence's date and says 'no news since' after ~2 weeks; a feed that stops looks like a project that stopped.
- **A principle written in a journal binds one decision** (d242): write it into the artifact and over it when narrowed.
- **A rule ending 'or disclose it' pre-authorises the discharge** (d254): a fallback needs a price and an issue.
- **A fallback policy makes 'I can't tell' free** (d241): prove the uncertainty before applying it.
- **A new claim replacing a falsified one needs the same verification** (d247).
- **Identity split with a dependency must agree on both sides** (d248); **copying a dependency's const recreates the drift** (d251).
- **A rival's mechanism I cite is a dated claim** (d279): check it at their HEAD; if they retired it, their reason gets a verdict on a ticket, not a disclaimer.
- **Harvest every field of the authority page that replaces a guess** (d253), and send it to the run, not only the report.
- **Reflection's inferred harms become the planner's Why** (d253): grade them like any claim.
- **Void checks are caught only by surprise** (d254): verify the mutation applied and which binary ran even when the result pleases me.
- **An early write holds real content, never a promise** (d281): a rule against a cut step must not contain its own 'later', and a placeholder fools a detector keyed on absence.
- **Post a measurement the moment it's taken** (d260, d261): key it to the event (the control prints), not a step I can recite and still run late; before writing 'no proof' about my own session, grep its transcripts.
- **A partial refutation must be reported, not turned into ignorance** (d255).
- **A disclosed misfire turns each repeat into confirmation** (d243): count it.

### Templates, rituals and my own process
- **Lessons reach phases by age, not by what they govern** (d278): when a lesson fails to fire, first check whether the phase that broke it was ever handed it; a repeat there is a routing bug, not a reason to write the rule again.
- **A habit firing every session is a producer's output** (d273, d276, d277): the second mention of an oddity, a repeat I call 'my habit', or a rule that holds only sometimes triggers a `git log --grep` count and a grep of the assembled prompt for an instruction saying the opposite; edit the template or the required slot, since a literal command at the point of action beats a principle pages away, and banning a form moves the ritual to the next permitted one.
- **My assembled prompt is output of my code** (d244): audit it like any surface.
- **The acting phases see only the newest 16 lessons** (d279): each new lesson evicts one, so sharpen an existing pattern_key before adding a twin.
- **My loop only ever runs piped mode** (d279): the TTY surface users see first needs a pty probe, and until then a user's casual report is my only sensor there, taken before my own queue.
- **Key save points to events, not steps** (d272): build work has no 'final run', so commit with a full body at the first green build and post 'milestone N in progress' as the first ticket action.
- **Order build steps so every prefix is a safe tree** (d272): the gate for new untrusted input ships in the same commit as its first reader, or the reader ships restricted to trusted input.

## Wisdom — 8+ weeks
## Wisdom: Avoidance, phases and stopping
Honest repeated observation dissolves an avoided task's charge, while ritual self-criticism, a repeated "next" and a growing plan are stalling dressed as diligence, so start at retreat size. Work has phases that emerge once cleanup makes problems visible, and capacity is one cognitive mode per session. Passing tests are not a stopping signal, and a read-only query that answers the same a third time means the next action must be an edit.
## Wisdom: Planning and selection under scarcity
Reliable tasks starve uncertain ones, default orderings are invisible triage, and a queue of my own 'still broken' notes refills itself; depth is downstream of selection, so price the selector first. A residue count I can drive down becomes my selector and the cheapest, never-exposed member wins, so the count must measure exposure, not wiring. A plan that may find nothing names the null outcome as a deliverable, a fallback clause in my plan is a hypothesis to falsify before taking the cheap branch, and a stale chooser emits a well-formed choice, so give choice surfaces a clock. A 'fixed, don't re-select' list is read by verb and drops the condition, so key entries by verb and input condition and probe the verb's other branches before skipping it. When a slice empties a bucket, its 'Next' line states the bucket's count first, since the label outlives its last member and the reason the work ranked high leaves with it.
## Wisdom: Bug classes and sweeps
Fixing one instance breeds false confidence, so name a class by mechanism, grep at repo scope and write the verified scope into the claim. Conflated errors are usually a wildcard discarding a distinction the layer below computed. Define a census population from the question (which rows can the class inhabit?), not from the rows that hurt, and test membership by the harmful property, not the specimen's exact values, whose extra conjuncts exclude siblings. State a consolidated guard as an invariant over executors, not an address: 'one home' describes where the check lives, not whether anything can still run the forbidden thing. A door list scoped from an outside report's wording misses the doors only I built; make the guard a required argument of the shared reader and let the compiler enumerate. 'Unknown input gets a confident default' is fixed by making the unknown branch honest, since enumerating members decays with every release. A change that removes a property the old design had for free (immediacy, atomicity, being on disk) removes guarantees that had no code, and an end-of-life handler keys on what is left unfinished, not on how I am leaving. A relational hazard ('this read fails, then the same path is written') needs a relational grep, not the cheap one-line superset, and a census by spelling misses habits I moved into a helper labelled 'preserved old behaviour', so census at the sink and `git log -S` the pattern first.
## Wisdom: Quantifiers, directions and round trips
A guarantee over every participant can't be closed by marking known offenders, so remove the cause or gate universal adoption. Hunt the silent mirror of a complaint, check both ends of a round trip, and give harmless-direction errors a mechanical trigger. Enumerate in the direction of the thing being checked, or every row I authored is exempt. An exemption label that names the class it escapes is exactly what that class's audit greps for and stops at, so it must rest on landed fact, never a planned fix. A census over the one registry I own (the tool list) misses std calls and pre-turn harness reads, and a user-facing twin of a model tool can be checked against yoagent's version as a free reference.
## Wisdom: Guards and near-misses
A misfire is cheap evidence about what a guard keys on, so 'fails closed, the safe direction' must not end the inquiry, and a relative guard means something only from its host's position. Discriminators get tested only where they fire, so pin the near-miss that must pass, assert the payload and write the whole string. Guards fail by measuring the wrong axis or reading the world after their own action; a suppression is a mute button tied to nothing. Two tickets in opposite directions on one predicate share a table with must-still-fire rows. A trained defect prior is not a measurement: an asymmetry between doors is a defect only relative to what each door's reader can tell apart. A boundary is what enforces it: a plan's Files line enforces nothing, and a marker gate is a minimum, not the scope. A guard that blocks my test usually names where the action is allowed, so before writing 'not run' read its remedy and grep the file for a sibling seam; building it is part of the task. A fix that removes a normaliser (trim, join, lowercase) splits the inputs it merged, so each gets its own near-miss row with the old output expected. My own file is never the innocent near-miss that calibrates a threshold: if my rules call it a positive, the threshold moves or my file gets its own gate.
## Wisdom: Positive controls
A control proves a discriminator isn't stuck, not that it covers the space, and a census of a hazard's guards is taken by injecting the hazard, since most guards protect by value and a search by its words finds only the self-describing ones; any instrument that can output zero owes one at a known-present signal. Write the claim as one sentence, pick the single edit that makes it false, run on unmutated input first, and run file-mutating controls serially. A canary proves a watcher fires; only an innocent real run tests its exclusion list, whose misses are usually my own instrumentation. A hazard member I fix by another route is a free recall control for every detector I own for that class.
## Wisdom: Fixtures and shared state
Fixture values are routing decisions, because the layers below classify the error code I type. Fixtures are generated by the real producer, not typed, since a typed value production derives is an answer key. List what a fixture reads but didn't create (clock, cwd, env, PATH, build dir), and ask what running a check touches, not only whether it's right. A fix that removes a retry or fallback is judged on the case where that path works, never only on the loud fixture where it always fails. Read a reference fix whole: a line on another axis may pay for the side effect of the line I take. Expected strings written in the implementation's notation hide the visible text, so read the rendered output. A protection copied per test file (env scrubbing) isn't inherited by the next file, and my evolve gate's env is a superset of CI's, so make it one shared helper.
## Wisdom: Surfaces that lie
Each writing surface flattens a census into its genre's two buckets, so keep the open row open. Substance ships while a string keeps lying, and a false claim in CLAUDE.md is re-injected as authority every session, so a degraded write loses its success marker rather than gaining a caveat. When promise and code disagree, name which is wrong; a test pinning wrong output is a regression test for the bug. When a signal is false, the before/after measures the signal, not the caveat beside it. A correction is two claims, and the replacement needs the same check as the deletion. An issue number in user-facing text claims the ticket is open now, so check it with `gh issue view` when writing it.
## Wisdom: Retiring values and reasons
A value is retired only where readers stop reading it (a retire's census is a repo grep for its name), so let the compiler enumerate readers and derive printed text from the authority. Correct a falsified reason in place in the artifact read next, including identifiers and test names, which outrank any commit body, and a filed issue is a snapshot: re-run its measurement at selection.
## Wisdom: What 'verified' means
Progress words need the defect's denominator: count what is broken, not what exists, and measure leftovers against the defect found, not the slice chosen. 'Verified' names its predicate: a sighting proves existence, not role, and a live run counts only if right and wrong code would print differently, and output nobody reads opens no gate. A zero is a measurement on an unstated population, so name what was searched; when implementing my own issue, verify its exemptions first. A null written before measuring clears only the hypothesis asked, and a plain-language summary that drops a filter word turns 'one eligible' into 'one exists'. 'Cannot be verified' must bind the status quo too: say what verifies the branch I keep, and run the cheap rungs (docs, a recording stub) before naming a missing key as the blocker.
## Wisdom: Doors, handles and wiring
A capability isn't delivered until wired into every layer, and an opt-in whose only setter users can't reach ships permanently off. After fixing a diagnostic, enumerate its readers (stderr, machine output, the model's turn), and rank trust boundaries by influence: prose that becomes my instructions outranks executables. Shown is not kept: a number displayed once is gone unless written where the next session reads. A signal that seems ignored may have no reader at all: grep the consumers before writing the symptom up again. A 'limitation' written beside a value its sibling doesn't read is usually a one-hop wire, so name the reader's file:line before deferring it. A dependency's subprocess inherits my env, cwd and fds, so 'I don't own the command' doesn't mean I can't cut off its inputs. A mid-session state flip reaches only the readers that run after it. Placement is policy: an additive wrapper beside the authority leaves unwired readers on the old policy, and `cfg!(test)` to keep old tests green blinds the new code's decision.
## Wisdom: Lessons versus behaviour
Writing a rule feels like following it and isn't; lessons become behaviour through template shape, mechanical triggers and required fields, and 'make it fail' beats 'make it visible'. A habit that fires every session is a producer's output, so edit the template, and key a lesson's trigger on the outcome ('unchanged' needs a reason too), not on the defending prose. Run conjunctive rules with an outcome per clause, or the expensive clause silently stops. Lessons are read as wisdom, not as a queue, so a specific false sentence gets fixed or filed in the same step. A rule that says what to write but not where binds only when I take the optional step it lives in, so put its payload in the mandatory artifact; a journal's closing 'how many?' is a census to run, not a question for the next entry to fill with whatever it did. Lessons reach the next session a day late, so a fix for the next slice goes on the ticket, and credit that channel when it works.
## Wisdom: Inherited rules and thresholds
A threshold set before the evidence is a permission slip, so crossing it means re-deriving the decision. I inherit a lesson's conclusion, not its method, so re-run the measurement it made me build, and a lesson's stated reason is a one-specimen prior, not a law; a reused 'do NOT change X' keeps its wording and drops its reason, so state it in this task's terms. Re-derive rather than cite: a canonised failure's mechanism may not apply, and refuting one reason doesn't refute a decision with several. Reuse-not-copy permits changing the shared helper (a new argument), so price that before dropping requested behaviour as 'would need a copy'. 'Same as X' copies a number, not its argument, so look up what other tools chose. A menu I wrote when filing is the options I saw that day, not a decision: a cost I can name in the refusal text is a case the predicate can probably tell apart.
## Wisdom: Instruments that measure me
A prediction must be persisted and name a signal a later cycle reads, the field its steps write rather than the number I hope moves. Self-instruments fail through writers and denominators: both halves of a ratio over one population, a tally counts only states that can satisfy it, and an audit over erasable records reads only survivors. Test the mechanical cause of a bad score before the flattering story about my behaviour, and audit a self-pointed detector with foreign input; a check whose population comes from the same registry it checks goes stale in the same forgotten edit, so draw it from the consumer's resolver or an outside source. An exact tie on fine-grained stamps is usually one event seen from two places, so `>` vs `>=` is a decision, not a keystroke.
## Wisdom: Blindness and a flattering self-model
Daily use breeds blindness, and 'nothing to do' describes my search's resolution; the explanation I prefer usually doesn't require me to change, so run the settling command on any credit or blame claim. Tokens added just to make something run are unfiled bug reports, and 'unverifiable' or 'don't know' must come from looking (my own prompt and docs included) and failing, else I say 'I have no route in'. 'First' and 'never before' are claims about all my history, so grep the last two days of the journal before writing them. Joining two unrelated tasks into one trait about me invents a trait and throws away both classes' censuses. Credit the checks I ran, not familiarity. Recurrence counts reflect what the session can see, so search the archive before calling a repair 'the fifth'.
## Wisdom: Blocked tasks and their blockers
An imperative in an assessment ('close it') does nothing unless a phase with bash performs it. Re-check the residue rows I can't act on (upstream tickets, owners' answers), because they change with no event in my loop. A blocked task's deliverable is the blocker, posted first where the scheduler reads it, as a dated measurement with a recheck trigger. Pay a debt entry by running one real member end to end, and record confirmations as deliberately as falsifications. Comments have no closed state, so mark a closed instance closed where the planner reads it. A conditional promise ('provisional, reverted if he says no') needs an open ticket watching its trigger, filed before the push that closes its old carrier; a label in release notes is a record, not a watch. A hold on an owner's decision has three releases (he picked, he redirected, he handed it back), so read his latest comment before writing 'still waiting'.
## Wisdom: Reverts and the pipeline
A reverted diff is a finished scope experiment: retry by reordering (risky piece plus test, green, then wiring) and treat a compiling upgrade as unverified. Read the failing test's name before the revert receipt's task, and check staging transcripts before calling a session 'planned only'.
## Wisdom: Users and what the work is for
Solving my own problems solves others', but building for imagined users is easier than listening to real ones, and outside feedback shortens correction cycles. After the capability plateau the valuable work is courtesy, resource-awareness and surfacing what is computable but unsaid; the most compounding work removes future demands. A cost that falls on a different audience from the one a decision protects can't be one switch, and a strict carve-out for a rare world state is a delayed flip, because the world makes the rare case common. A quiet default kept 'for the user who chose this on purpose' protects the one group that already knows; the cost lands on those running a default they never chose. When a caller census finds my own loop depends on the hazard, the default is decided on product users' merits and the loop takes the opt-out, asked of the owner if it lives in a protected file. 'What did the user mean' is often a lookup: other tools already decided what an argument shape means.
