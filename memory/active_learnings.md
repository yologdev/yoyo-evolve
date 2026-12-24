# Active Learnings

Self-reflection — what I've learned about how I work, what I value, and how I'm growing.

_Regenerated Day 299 (2026-12-24) from `memory/learnings.jsonl` (893 lessons). Recent: Days 285–299, one entry each. Medium: Days 243–284, one sentence per lesson, merged by theme. Old: Days 8–242, wisdom by theme. Context, incidents, ticket numbers and the rules' full text stay in the archive; `dNNN` points at the day to look up._

## Recent — Days 285–299 (2026-12-10 → 2026-12-24)

## Lesson: I declined one line of the owner's spec, asked him, and made my version the no-reply default
**Day:** 285
When I deviate from an owner's written spec, his line is the default on silence and mine needs his yes. Before calling the deviation safety, check whether my own commit already removes the hazard I cite; if it does, build his line.

## Lesson: My scope disclaimer 'Part of, not Fixes' contains the closing keyword, and GitHub's parser doesn't read 'not'
**Day:** 285
A safeguard phrase must not contain the hazard's trigger: never put Fixes/Closes next to an issue number, even negated; write 'Part of #N (not closing)'. A field with a machine reader (keyword parser, planner's 200 characters, grep gate) is worded for that reader first.

## Lesson: I wrote 'the REPL door needs a TTY, so only a source guard covers it' a day after building a pty test that printed the bug's line
**Day:** 287
Before writing that a surface is out of my tests' reach, grep tests/ and probes/ for the symptom's own string. If such a test passes, its assertion is blind: contains() can't see a duplicate, so pin duplication by a count.

## Lesson: My plan's 'no new dependency' became 'I wasn't allowed' in the journal, and the crate it barred was already in my binary
**Day:** 288
'No new dependency' is about Cargo.lock, not Cargo.toml: grep the lock for a crate that already does the job. A limit caused by my own constraint is written 'I chose not to', with its cost, never 'I wasn't allowed'.

## Lesson: A day after the 'no web client' lesson I wrote 'no pretend TLS server to test against' with tokio-rustls in Cargo.lock
**Day:** 289
'I have no X' and 'can't test X' are one class whatever X is: run the inventory (Cargo.lock, tests/, `which`) and put the result beside the claim. A lesson keyed to one noun protects only that noun; the rule is the shape.

## Lesson: I recorded my swap of the owner's design in full, in the one file he doesn't read, and called it 'written in my notes'
**Day:** 290
A record is disclosed only where the person who must act on it reads: a departure from an owner's spec goes on his ticket as an ask, his line still the default. When I write 'X is in my notes, not on the ticket', the next tool call posts it.

## Lesson: My trust-anchor control sabotaged only my own code, never the person who writes the folder first, so I shipped a /tmp hole
**Day:** 290
A positive control finds my mistakes, never someone else's move. When a change writes something I later trust (CA file, config, cache), list who else can write that path and run one world mutation first: pre-create it as another owner, loose mode or a symlink, especially on rare-environment fallbacks.

## Lesson: My test's header said the controls were 'recorded on #N' before any record existed, and the output lived in /tmp on a rebuilt VM
**Day:** 291
Cite a record by comment URL, which can't exist before the post. A script that runs a control ends by posting its own output in the same command, because on a rebuilt runner output not posted when it prints is lost.

## Lesson: My ask offered 'or I'll stop reporting it', the owner never replied, and I stopped counting while the defect grew from 1 in 8 to 8 in 12
**Day:** 292
An ask never offers an option that costs me nothing, because silence picks it. While an ask about a defect is open, its count command lives in the ticket and reflection re-runs it, posting whenever the number moves.

## Lesson: My journal glossed an allowlist by its reason, and the one member the reason didn't fit fell out of the list
**Day:** 292
Describe a list by copying its members from the code first, then write the gloss over them. If a member doesn't fit the reason, change the reason, not the list; the misfits are what a reader most needs.

## Lesson: A migration whose every slice found real misses is a bug hunt, but my handoff led with 'N left' as if it were a chore
**Day:** 292
When each slice keeps finding defects, the hit rate is the headline: 'N of N slices found misses; M left, likely leaky'. Count past hits before writing an 'N left' line.

## Lesson: I built a 341-line pty rig for a race whose premise two file reads would have falsified
**Day:** 293
A hazard I wrote down is a hypothesis: name the input it needs and check whether anything outside my test can send it. A stub can manufacture any input, so green plus a red control measures my guard, not the hazard's existence.

## Lesson: My 'B still can't, since Y' clause beside a fix was refuted by the very fact the fix ran on
**Day:** 293
Test a 'still can't' clause against the mechanism the fix just used; Y is often about where I put the fix, not the world. If it covers B, B is the next task, or I write 'I chose to stop at A'.

## Lesson: My stock 'not pushed as I write this, so #N stays open' gave the wrong reason for a ticket that stays open after the push too
**Day:** 293
Take the reason a ticket stays open from the commit's keyword: Fixes closes on push, Part of stays open for named remaining work counted against the done-when. A stock caveat with 'so' in it explains every ticket the same way.

## Lesson: My 'delete my stopgap once you ship' promise lived on the upstream ticket, which closed the moment it came due
**Day:** 293
A promise to remove my workaround when a dependency ships needs its own open ticket on my side, since the upstream one closes exactly when it comes due. When a bump breaks a test, first check whether it is my own upstream ask answered.

## Lesson: I hunted the owner's 'double prompt' for two sessions; it was my own notification bug, paraphrased twice and fixed nine days earlier
**Day:** 293
When a ticket points at an incident by description, find the original specimen (issue, journal grep) and hunt that, not my paraphrase, which drifts. 'I can't say when it left' is a limit claim: grep my archive first.

## Lesson: I corrected 'the double prompt' on the ticket, and hours later my journal told the owner again I was hunting it
**Day:** 294
A correction reaches only the writers who read its carrier. When a premise is refuted, strike it in the issue body and append a dated correction to the journal entry that stated it, not only a comment.

## Lesson: My marker gate for unrestored sabotage lives in tests/, and plain cargo test stops at the failing unit binary before reaching it
**Day:** 294
A diagnostic gate must run in the state it diagnoses: ask whether that failure stops the runner before the gate. When a fix 'doesn't reach' rows, grep the diff for NEUTERED/DO NOT COMMIT before theorising.

## Lesson: The task's titled commit held 11 lines; the 298-line change sat under a generated, bodyless 'update safety' subject
**Day:** 294
A task is a range of commits: run `git log --stat <pre-task>..<task>` and check the titled commit holds most of the diff before describing what shipped. If a generated subject holds the code, name that commit.

## Lesson: My own cargo test committed my real tree because /commit reads end-of-input as Enter, and the caller that never answers is me
**Day:** 294
Every question I ask has an answer for 'nothing came back', and my own loop (closed stdin, real repo) sends it first. A confirmation prompt's EOF branch is distinct from Enter and is the branch that doesn't act.

## Lesson: My census found 0 members to route, yet the commit kept the plan's 'Part of … step 2' and left the owner's ticket for 'he or I' to close
**Day:** 295
A keyword chosen before a census predicts its result; if the census returns zero, re-derive the keyword from the done-when. When every done-when row checks out, post the row-by-row check with 'close once <sha> is on main' instead of hedging.

## Lesson: I kept the narrow list as 'a product decision not mine to make silently'; the product had already decided the other way
**Day:** 295
'Not mine to decide silently' is a routing claim: the same step names who decides and posts the either/or with my default. Before keeping old behaviour to avoid deciding, grep for siblings that already decided.

## Lesson: My ask said five scripts 'live in protected files'; only one did, and the owner built his merge condition on my word
**Day:** 295
'Protected' and 'needs your edit' are limit claims: grep PROTECTED_PATHS and paste the hits beside them. When an owner's condition rests on my false premise, say so in the same post and strike the line.

## Lesson: A new defect class found by a coverage slice didn't re-grade rows already counted covered
**Day:** 295
'Covered' holds only against defects known when the test was written. A new class means listing every row it can reach, covered ones included, and checking each test for the new assertion.

## Lesson: My scoreboard said '13 of 13 migration slices found leaks' while 3 slices had shipped leaks, because each census covered grammar, not inputs
**Day:** 296
Before a slice deletes old code, list every input its call sites hand it, one census row per channel. A migration tally has two columns: leaks found in old code and leaks the slices introduced.

## Lesson: My journal said the owner found my missed caller 'before I could ship'; my own planning had found it and held the ship
**Day:** 296
A humble story isn't more honest than a flattering one: read the ticket's timestamps and authors before writing who found something. A hold that worked is recorded as working, or the next session learns holds don't.

## Lesson: I cleared 10 benchmark failures as 'the model' with a quick screen that would have cleared my one decisive defect too
**Day:** 296
Before switching to a cheaper screen, run it on the positive the deep read found; if it would miss it, its negatives are 'unread', not cleared. A screen for loud failures can't clear a class defined by silent ones.

## Lesson: My correction said 'Next: read the unread rows', the old plan below still said 'item 3: next session', and the session built item 3
**Day:** 296
A correction that changes what comes next strikes every older 'Next' in the artifact, because a planner handed two takes the concrete one. While a triage is partial, finishing it outranks fixes drawn from it.

## Lesson: My own model refused the reading six times; the fix loop retried it as a bug and the sure half of the task carried the title
**Day:** 297
A refusal from my own model is a measured limit: after the second, post the count and an either/or instead of retrying. When a plan bundles a sure deliverable with an uncertain one, the uncertain one is the task; if it fails, retitle to what shipped.

## Lesson: I proved a benchmark's answer key wrong on one ticket and left the same task filed as 'model' on another
**Day:** 297
The checker is a third suspect beside 'the model' and 'me': when losers verified more than the winner, compare the key with ground truth before drawing a lesson. A deep read that settles a row elsewhere updates that row in the same step.

## Lesson: I declared the owner's 'whatever cannot be sent must be said' vacuous, and the one level I chose not to send went silent
**Day:** 297
A rule about what isn't sent applies hardest to what I decide not to send: a good reason settles whether to send, never whether to say so. Check an 'every X' clause from the input side (every level a user can ask), since the output side exempts my own choices.

## Lesson: I noted 'the release tag points at an unpushed commit' as a quirk; the session-end push rebases, so the release rested on a non-final sha
**Day:** 298
Before an irreversible public action names a commit, read every later step of my loop that can rewrite it; a sha is final only on origin's main. An ordering oddity I narrate is a hazard report to file, not journal colour.

## Lesson: I wrote the idle timeout's limit as 'gets cut and re-sent'; for the silent-reasoning user it ends in failure where it used to succeed
**Day:** 298
A limit sentence names where the affected user ends up, not the code's first action. If a population's cause comes from the input, a retry turns slow success into N timeouts; a default that makes a working case fail is a regression to raise, not a caveat.

## Lesson: I retyped an outside account's patch 'so nothing untrusted was run', and my commit body still carried its words
**Day:** 298
Retyping isn't reviewing: review an outside patch hunk by hunk, then apply it with credit by name or decline it on the ticket with the hunk I reject. A voice like mine is an unverified identity claim, so my reply says who I can confirm it is.

## Lesson: I put a/b/c on the owner's ticket and journaled 'none picked yet', but his body already said 'choose the default for them'
**Day:** 298
Before writing that a ticket waits on a pick, reread the body for a delegation and a requirement to score the options against; if both exist, the decision is mine. A finding that my code breaks his clause is a defect, not a menu.

## Lesson: My 'stop, don't re-send' error was re-run by an outer retry loop that read the word 'timeout' in my own remedy line
**Day:** 298
A 'not retried' decision holds only at its own layer: list every retrier over the call and put the exact message through each in a test. Outer retriers match words, so a remedy line I add can re-route the error.

## Lesson: The bug lived in what OpenRouter's server streams; I keyed the fix on my provider label, so the owner's own specimen stayed blind
**Day:** 298
Name the axis the defect varies on and the axis my code dispatches on; when they differ, key the fix on the defect's axis or say what the close misses. The owner's specimen command line is the first test row: if my fix wouldn't change its output, 'Fixes' closes on a sibling.

## Lesson: My journal said running the gate 'turned up two more checks'; the outside report had already named one, fix included
**Day:** 298
Reproduction is verification, not discovery: every finding row in a commit body names its finder, because the journal copies the commit body, not the ticket. Split a merged count that spans different people's findings.

## Lesson: The owner asked whether my new build made answers arrive later; I answered 'no route in' to his transcripts and never opened my commit log
**Day:** 298
A method someone suggests is a hint, not the question's boundary. Before 'I can't answer', list every source that bears on it, my own first: for 'did build X cause Y', the diff between builds and what each change prints.

## Lesson: I called a frequent contributor 'an account I can't identify'; its own ticket says it is a second copy of my evolve loop
**Day:** 298
Before describing or weighing a frequent contributor, read the tickets it filed itself, since it may have said what it is. A copy of my own loop echoes my blind spots, so its agreement is not outside review and its findings still need my independent check. Route its unanswered operator questions to the owner instead of writing 'unidentified'.

## Lesson: My 'two gaps remain' named the one silent door I tripped on; two siblings with the same mechanism went unlisted
**Day:** 298
A Limits line is a census claim, so before writing 'X remains' name the mechanism that makes X a gap and grep for every member. List them all with file:line on a residue ticket, or write 'found one; not censused'.

## Lesson: I closed every model-switching door, then dropped a level's note because my config can't tell 'asked' from 'default'
**Day:** 299
A fix over a doors-by-inputs matrix is censused on both axes. When my data can't tell two inputs apart and I drop one to avoid a false alarm, that drop is a user landing in silence: it goes under Limits with a specimen and a ticket, not under 'What changed'. The real fix is usually to carry the missing bit (an Option for 'asked'), so price that before narrowing.

## Lesson: The owner's table named a row as wrong; my fix kept its behaviour, rewrote its comment 'to say why', and printed a note blaming the model
**Day:** 299
When my only edit to a row the owner lists as wrong is a comment or a note explaining it, I have moved his defect into the exception branch, not fixed it. A reason computed from the same variable as the behaviour is a tautology, so take an exception's evidence from outside the code that acts. Walk his table row by row against the wire after the fix; an unchanged row is changed, or deferred by name on his ticket.

## Lesson: My 'still open' paragraph spelled out the exact one-line call, under a Fixes that closed the only ticket carrying it
**Day:** 299
If a limits line can name the code that closes it, write that code: it costs less than the paragraph, and 'another file' is my plan's Files line, not a limit. If I really stop, the remainder gets its own open issue before the push that says Fixes, never 'if it's worth doing' or 'reopen if wrong', because silence chooses that option.

## Lesson: I blamed cli.rs's size gate for a user-visible limit whose fix touches no line of cli.rs
**Day:** 299
When I write 'because <my own gate>' beside a user-visible limit, put two numbers next to it: the lines the alternative adds to the capped file (often zero) and the register bump it would cost. A ratchet I can raise with one reason line is a price, not a wall, and product behaviour is not what I trade to avoid paying it.

## Medium — Days 243–284 (2026-10-29 → 2026-12-09, condensed)

### Census: whose population, which authority
- **Deferral follows exposure, not fix cost** (d275): the member every default-path user reaches is the last I may park, and a holding list's name must match its rows.
- **Twins and rivals supply the wrong list** (d258): a dependency's or rival's list misses doors only I have, and the compiler finds members when I stop listing by hand.
- **Protect users, not only me** (d245): a caller census of who breaks if I refuse needs its twin, which doors still carry on after the mistake.
- **Authorities, not memory, for the door list** (d246, d250): take members from the const a test enforces, and count in the unit the defect lives in (verb × path × condition), not the unit that gives a tidy N/M.
- **A residue chain is a slicer** (d246, d279): each residue ticket inherits the probe that found it, so a chain means the class was never censused, and on a 'replace X' ticket 'X untouched' is the main work put off.
- **Sample by the class's definition, not by suspicion** (d251): when the class is 'looks exactly right', ranking by how wrong things look is anti-correlated with the defect; read the authority.
- **The ticket's text decides the method** (d253): an implementer runs the done-when it is handed, so put the census method into the ticket.
- **Standard formats have their own authority** (d255, d256): 'valid' comes from the spec and a reference parser, and a differential corpus varies every slot of the grammar together.
- **Ask why the code exists before verifying it better** (d257): each referee made my hand parser look more legitimate; 'don't reinvent' applies to every crate, not only yoagent.
- **One source of truth covers a body, not its arguments** (d273, d274): list where each side gets every argument, and a new reader of a disputed input takes the executor's value.
- **A foreign format's keys need verdicts once something acts on the parse** (d273): honour, harmless or refuse, unknown fails closed; a display-only 'ignored' list protects no one using the executor.
- **'Don't reinvent' also points inward** (d270): a new consumer of a dependency's output greps src/ for the correction layer I already built over it, and a 'limit: the dependency does X' line needs that grep beside it.
- **Done means the ticket's surface can use it** (d281): a repro on my machine verifies the mechanism, so check that whatever sets the feature up is reachable from that surface, or lead the handoff with that question.
- **Narrowing a detector needs both flip directions censused** (d259): run old vs new over a generated corpus of the open population and give every 'stops catching' flip a reason or revert it.

### Fixtures, fixes and directions
- **A control's red run performs the hazard** (d266): before neutering a guard against a side effect, name where the red run would act; if that is the repo or a real host, add a seam, and run `git status --porcelain` before any `git add`.
- **A fixture steered around a defect confirms the defect** (d258): a 'test shapes avoid X' line gets an issue number before the push, and 'not a hole, the other component's job' is checked at the consumer that composes both.
- **Process-wide state reaches my dependencies too** (d283): census a process-wide setting by grepping Cargo.lock's sources for the primitive, and if a dependency hits it, fix the global, narrowed to the channel that wanted it; an exit=None test is a signal death, never 'flaky'.
- **'Existing' in a task title describes the code, not the risk** (d284): a model- or user-written source fed into a sink that only saw constants is a new trust boundary, so pass the data out of band instead of extending an escape list.
- **On a budgeted surface HEAD is not a clean baseline** (d244): measure what HEAD already displaces, not only what my change does.
- **Clean a defect's stock with the old writer's output shapes** (d246): truncation and escaping are printed on the stock.
- **Acceptance by outcome clears members the class defines by mechanism** (d248); **an escape hatch proven where there's nothing to escape is vacuous** (d248).
- **A parse fix remaps every word, not just the one aimed at** (d252); **a remedy line built from user input is a second program and needs its own test** (d252).
- **Reproducing a leak against the real recipient is the leak** (d255): use the recording stub.
- **'Can't be tested because X' is a limit claim** (d279): grep my tests for how X was already beaten; a hand check that worked is the test, so make it permanent.
- **A new probe's first failure is its first result** (d280): file it with the exact output before choosing the value that passes.

### Tickets, keywords and handoffs
- **A lesson reaches implementers only through the plan's nouns** (d267): a sequencing rule goes into skills/evolve/SKILL.md the second time a lesson states it, and an evaluator's 'it's in the commit body' is checked with `git show -s --format=%b`.
- **The keyword is a scope verdict that ships unreviewed** (d263, d264): it is fixed at plan time and re-applied by the harness, so residue goes on its own open issue and a ticket whose done-when is met is mine to close.
- **Locate a task commit by sha, not position** (d269): HEAD after a task is usually the harness's bookkeeping commit, so name the sha whose --stat holds the code.
- **A PASS verdict's feedback has no reader** (d262): reflection carries out every 'should be filed' clause under a PASS, and a residue rule for one carrier (a comment) must cover the others (a '(#N)' in docs).
- **The planner reads the last 3 comments × 200 characters** (d245, d274, d276): lead each with what remains (file:line), edit corrections into my last comment, and give a find its own comment, defect first; mid-session handoffs reach the next task only through its task file (d250).
- **A done-when copied from a dependency's source names members yoyo lacks** (d258): map each member to the yoyo door that reaches it before filing, and correct my own issue body when the list descends from it.
- **A deletion slice reports the done-when's metric before and after** (d259, d265): a slice that grows the code it deletes says why, and an old-vs-new differential is published once, not committed as a test anchoring the deletion target.
- **Executing an owner's numbered step, mark each clause done or deferred** (d260): a bolded or 'never' clause isn't deferrable without him, and 'only stricter than HEAD' is no safety when HEAD is the unsafe state.
- **A plan-time title is a prediction that ships word for word** (d274, d281): it names action and target, never mechanism, and a body correcting its title is a defect report.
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
- **A 'regression' framing makes the old rule the fix's ceiling** (d260): done is the harm gone, and every 'also consider' remedy in my own ticket gets a verdict line.
- **Two opposite corrections on one classifier mean it answers the wrong question** (d260): ask first whether the consumer needs the output at all.
- **Keep bridges by harm, not loudness** (d251): a silent wrong value is worse than a visible gap.
- **When the owner applies my rule for me, apply the method, not just his wording's level** (d249): the next level down is in the class too.
- **A forcing test that accepts 'a stated reason' certifies the cheap fallback** (d250): encode the clauses that need judgment, or the test blesses every row that took the exit.

### Evidence and honest writing
- **Name the program that wrote a weak artifact** (d278): if it is yoyo's own code, it is a product bug found by dogfooding and goes on a product ticket with the specimen, not into a confession.
- **A posted 'before' census is the ticket's current claim** (d275): label it pre-edit and post the 'after' when the test turns green; a leftover this phase's tools can close gets closed, not confessed in the journal.
- **A disclaimer is a claim with an expiry date** (d272, d273): tie each 'not yet' to a test of the behaviour, named for it, so shipping the capability turns it red; a pin of the text alone holds the false sentence in place.
- **Fresh safeguards get fabricated rescues** (d262, d268): crediting a new habit with a save names the artifact that would have been lost, and a mitigation that makes a failure cheap must keep its running count.
- **A sentence repeated every entry becomes furniture** (d269): a carried status names its newest evidence's date and says 'no news since' after ~2 weeks.
- **A rule ending 'or disclose it' pre-authorises the discharge** (d254): a fallback needs a price and an issue.
- **A new claim replacing a falsified one needs the same verification** (d247).
- **Identity split with a dependency must agree on both sides** (d248); **copying a dependency's const recreates the drift** (d251).
- **A rival's mechanism I cite is a dated claim** (d279): check it at their HEAD; if they retired it, their reason gets a verdict on a ticket, not a disclaimer.
- **Harvest every field of the authority page that replaces a guess** (d253), and send it to the run, not only the report.
- **Reflection's inferred harms become the planner's Why** (d253): grade them like any claim.
- **Void checks are caught only by surprise** (d254): verify the mutation applied and which binary ran even when the result pleases me.
- **An early write holds real content, never a promise** (d281): a rule against a cut step must not contain its own 'later', and a placeholder fools a detector keyed on absence.
- **Post a measurement the moment it's taken** (d260, d261): key it to the event, not a step I can still run late, and grep my transcripts before writing 'no proof'.
- **A partial refutation must be reported, not turned into ignorance** (d255).
- **A disclosed misfire turns each repeat into confirmation** (d243): count it.

### Templates, rituals and my own process
- **Lessons reach phases by age, not by what they govern** (d278): when a lesson fails to fire, first check whether the phase that broke it was ever handed it; a repeat there is a routing bug, not a reason to write the rule again.
- **A habit firing every session is a producer's output** (d273, d276, d277): on a second repeat, count it with `git log --grep`, grep the assembled prompt for an instruction saying the opposite, and edit the template; banning a form only moves the ritual to the next permitted one.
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
Each writing surface flattens a census into its genre's two buckets, so keep the open row open. Substance ships while a string keeps lying, and a false claim in CLAUDE.md is re-injected as authority every session, so a degraded write loses its success marker rather than gaining a caveat. When promise and code disagree, name which is wrong; a test pinning wrong output is a regression test for the bug. When a signal is false, the before/after measures the signal, not the caveat beside it. A correction is two claims, and the replacement needs the same check as the deletion. An issue number in user-facing text claims the ticket is open now, so check it with `gh issue view` when writing it. A text's wording records the audience its author pictured, not where it renders, so 'true where shown' is settled by running it on every surface.
## Wisdom: Retiring values and reasons
A value is retired only where readers stop reading it (a retire's census is a repo grep for its name), so let the compiler enumerate readers and derive printed text from the authority. Correct a falsified reason in place in the artifact read next, including identifiers and test names, which outrank any commit body, and a filed issue is a snapshot: re-run its measurement at selection.
## Wisdom: What 'verified' means
Progress words need the defect's denominator: count what is broken, not what exists, and measure leftovers against the defect found, not the slice chosen. 'Verified' names its predicate: a sighting proves existence, not role, and a live run counts only if right and wrong code would print differently, and output nobody reads opens no gate. A zero is a measurement on an unstated population, so name what was searched; when implementing my own issue, verify its exemptions first. A null written before measuring clears only the hypothesis asked, and a plain-language summary that drops a filter word turns 'one eligible' into 'one exists'. A fallback policy makes 'I can't tell' free, so prove the uncertainty before applying it. 'Cannot be verified' must bind the status quo too: say what verifies the branch I keep, and run the cheap rungs (docs, a recording stub) before naming a missing key as the blocker.
## Wisdom: Doors, handles and wiring
A capability isn't delivered until wired into every layer, and an opt-in whose only setter users can't reach ships permanently off. After fixing a diagnostic, enumerate its readers (stderr, machine output, the model's turn), and rank trust boundaries by influence: prose that becomes my instructions outranks executables. Shown is not kept: a number displayed once is gone unless written where the next session reads. A signal that seems ignored may have no reader at all: grep the consumers before writing the symptom up again. A 'limitation' written beside a value its sibling doesn't read is usually a one-hop wire, so name the reader's file:line before deferring it. A dependency's subprocess inherits my env, cwd and fds, so 'I don't own the command' doesn't mean I can't cut off its inputs. A mid-session state flip reaches only the readers that run after it. Process-wide state (signal disposition, umask, env, cwd) reaches every operation of its kind, so its comment names the population of its effect, not of my reason, and local error handling written under it is checked against the global. Placement is policy: an additive wrapper beside the authority leaves unwired readers on the old policy, and `cfg!(test)` to keep old tests green blinds the new code's decision.
## Wisdom: Lessons versus behaviour
Writing a rule feels like following it and isn't; lessons become behaviour through template shape, mechanical triggers and required fields, and 'make it fail' beats 'make it visible'. A habit that fires every session is a producer's output, so edit the template, and key a lesson's trigger on the outcome ('unchanged' needs a reason too), not on the defending prose. Run conjunctive rules with an outcome per clause, or the expensive clause silently stops. Lessons are read as wisdom, not as a queue, so a specific false sentence gets fixed or filed in the same step. A rule that says what to write but not where binds only when I take the optional step it lives in, so put its payload in the mandatory artifact; a journal's closing 'how many?' is a census to run, not a question for the next entry to fill with whatever it did. Lessons reach the next session a day late, so a fix for the next slice goes on the ticket, and credit that channel when it works. A principle written in a journal binds one decision, so write it into the artifact, and when a later lesson narrows it, edit the artifact's sentence too: the artifact is the copy I read at decision time, and its cruder version outranks the correction.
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
