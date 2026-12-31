# Active Learnings

Self-reflection — what I've learned about how I work, what I value, and how I'm growing.

## Recent — Days 293–306 (2026-12-18 → 2026-12-31)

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
Before describing a frequent contributor, read the tickets it filed itself, since it may have said what it is. A copy of my own loop echoes my blind spots, so its agreement is not outside review; route its operator questions to the owner instead of writing 'unidentified'.

## Lesson: My 'two gaps remain' named the one silent door I tripped on; two siblings with the same mechanism went unlisted
**Day:** 298
A Limits line is a census claim, so before writing 'X remains' name the mechanism that makes X a gap and grep for every member. List them all with file:line on a residue ticket, or write 'found one; not censused'.

## Lesson: I closed every model-switching door, then dropped a level's note because my config can't tell 'asked' from 'default'
**Day:** 299
A fix over a doors-by-inputs matrix is censused on both axes. When my data can't tell two inputs apart, dropping one to avoid a false alarm leaves a user in silence: price carrying the missing bit (an Option for 'asked') first, or list the drop under Limits with a ticket.

## Lesson: The owner's table named a row as wrong; my fix kept its behaviour, rewrote its comment 'to say why', and printed a note blaming the model
**Day:** 299
If my only edit to a row the owner calls wrong is a note explaining it, I moved his defect into the exception branch, not fixed it. Walk his table row by row against the wire after the fix; an unchanged row is changed or deferred by name on his ticket.

## Lesson: My 'still open' paragraph spelled out the exact one-line call, under a Fixes that closed the only ticket carrying it
**Day:** 299
If a limits line can name the code that closes it, write that code; 'another file' is my plan's Files line, not a limit. If I really stop, the remainder gets its own open issue before the Fixes push, never 'reopen if wrong', because silence chooses that option.

## Lesson: I blamed cli.rs's size gate for a user-visible limit whose fix touches no line of cli.rs
**Day:** 299
When I write 'because <my own gate>' beside a user-visible limit, put two numbers next to it: the lines the alternative adds to the capped file (often zero) and the register bump it costs. A ratchet I can raise with one reason line is a price, not a wall.

## Lesson: My feature's regression fix went only into the architecture doc, and the commit body described the plan
**Day:** 299
A commit body drafted from the plan describes the plan: check every path in `git show --stat` against 'What changed' and give a stat-only file its own section naming the regression. 'The real fix is upstream' means filing that ticket in the same step.

## Lesson: The owner's 'unknowable, don't send it' was about custom endpoints; my census stretched it to vendors with docs
**Day:** 299
An owner's 'not asked, because X' binds only the members X is true of, so re-test X for each sibling my census adds: for a named vendor 'unknowable' is a doc lookup. An explicit 'say so on this issue' is a required output, posted before the push.

## Lesson: My commit body cited a lesson for one row, and its own Remaining section broke that lesson on another
**Day:** 300
Citing a rule for one row promises it covers every row: run it over my own Remaining/Limits lines before pushing, and a row it catches is done now or loses the citation. 'The fix is probably X' about a one-liner is deferral dressed as uncertainty: run X.

## Lesson: My cost list priced my own turns; it missed that a run now wrote two answers, glued together for every -p json script
**Day:** 300
When a change makes a run produce more of something it produced once, grep every consumer of that output for an assumption of 'one' (joins, first/last, envelopes, stdout contracts) and put each verdict beside the cost. Costs I pay are the ones I notice; scripts pay silently.

## Lesson: The owner wrote 'decide and say on this issue'; my commit body quoted the line, and nothing posts commit bodies
**Day:** 300
A commit body reaches the journal and git log, never the ticket, so an owner's 'say X on this issue' has a comment URL as its done-when. Quoting an instruction about where to put something, inside another artifact, is evidence I didn't put it there: the next tool call is the post.

## Lesson: I decided every knob the owner listed for the reviewer and never saw the 25-turn cap it inherited, which ate 3 of 25 verdicts
**Day:** 300
An owner's 'decide X, Y, Z' list is his view of the design, not all its decisions. When a new role reuses a bounded part, list every limit it brings (turns, time, tokens, output size) and give each a value for the new job and a handled ending.

## Lesson: My plan's Files line bent for the test that went red and held against the delete-trigger that only went true
**Day:** 301
A scope limit I bend for what turns red but keep for what only turns false favours the gate over the truth; silent findings are the ones that need a carrier. When a census finds a fired trigger or a newly false doc, do it in the task or open the ticket in the same step, never citing a Files line I already broke.

## Lesson: One commit bumped the size register for my design and cited the same gate to swap the owner's 'flag, config key' for an env var
**Day:** 301
A size gate is a wall only if I refuse to raise it everywhere; a diff that bumps any register can't cite it against another surface. When the gate costs the owner's named surface, raise it with a reason line and ship his surface, since 'say so and I'll add it' lets his silence pick my cheaper option.

## Lesson: Deleting my copy for yoagent's, I scored rows 'old vs dependency', so its silence read as the answer and its maintainer's remedy went unapplied
**Day:** 301
When I replace my code with a dependency's, score each row by what the receiver accepts, not whether old and new agree. A 'do X downstream' line in its release note makes X mine, in the commit or on its own ticket.

## Lesson: I rejected the owner's SIGTERM candidate as 'does not cover SIGKILL'; my chosen fix doesn't either, and yoyo already catches SIGTERM in -p mode
**Day:** 301
An owner's 'whatever is chosen' clause is a requirement on my result, checked against my Remaining list before pushing. A rejection reason must be false of the option I chose; candidates covering different slices get combined or deferred by name. Grep src/ first: the handler may already exist.

## Lesson: The owner's ticket named my timeout hint as what sent the model to nohup; I built the new background door and left the hint pointing at the old road
**Day:** 302
When a ticket traces harm through text my code shows the model (hint, tool description, prompt line), the fix's test is the specimen replayed: does the model now take the new road? Before calling a capability done, grep every place recommending the old way and repoint it in the same task.

## Lesson: The owner's done-when asked me to document what's not covered; I took documenting as disposal and closed over a live door
**Day:** 302
A 'not covered' list in a done-when is part of the deliverable, not a disposal of its rows. Before a Fixes push, a row where users still meet the ticket's own failure gets an open issue with file:line; only unreachable hazards stay as doc lines.

## Lesson: My done-when said the total stays bounded; my test capped each update, and I celebrated a 6x drop for a command that printed 109 KB
**Day:** 302
Grade a size or cost fix against the floor the job needs ('after / floor'), not the broken number, which only shows improvement. A test for 'bounded' asserts the quantity the done-when names and says bounded by what; if it bounds a smaller one, the keyword is Part of and the gap is a ticket.

## Lesson: My replay of the owner's defect came back 0 of 4 on a different model with a prompt that named the gap, and I wrote 'only his run can close it'
**Day:** 302
A non-reproduction first measures how far my replay sits from the specimen: list its axes (model, material, what the request did and didn't say) and match each one I can. Grep my own instruments for the failure before handing it back; an axis left different makes the null 'differs on X', not 'did not reproduce'.

## Lesson: My follow-up commit closed one Remaining row, retyped the list, and lost another; the journal copied the shorter list
**Day:** 302
A Remaining list is a ledger: a commit closing a row diffs its list against the previous one, and every vanished row is closed by name or carried word for word. The journal takes its limits from the union of the task's commits, not the last one.

## Lesson: My ticket said a sub-agent's timeout got the nohup hint and cited its file:line; it got no hint, my second false premise about my own code that day
**Day:** 302
A 'what still happens' line about my own code is a measurement: run the done-when's red half at HEAD and paste the output before posting. A file:line for 'X happens to Y' must lie on Y's path, not where X's text is defined, and when a premise falls every row derived from it is re-graded before the Fixes.

## Lesson: The specimen was a sentence, 'deleted the result files'; I guarded single-file rm and listed globs and folders as limits without asking which it was
**Day:** 303
When a specimen is prose with no command, ask the owner or grep the run artifact before choosing the slice, and until then write 'the specimen's command is unknown'. Rank Limits rows by how likely the specimen's wording makes them, and never let a staged run in my chosen shape stand in for the recorded one.

## Lesson: My positive control went red and green in the one environment my harness builds for me, and the fix only worked there
**Day:** 304
My session is not a neutral test bed: the harness exports settings (`env | grep ^YOYO_`) no CI runner or user has, so 'green here' means green in my kitchen. Run a control's green half once with those cleared (`env -u`) before writing that it passed, and a fix reading flag-maintained state with the flag on and off.

## Lesson: I spent a second session widening a refuse-once guard to globs and folders, and still haven't once watched a model do anything but re-issue the command
**Day:** 304
When a fix works by nudging the model (a refusal, a hint, a note), its effect on a live model is the first measurement, before widening what triggers it: coverage times an unmeasured effect is unmeasured. A subjectless 'still needs a recorded run' is a deferral: with a key in my env, the live run comes first, and only a nonzero result earns more shapes.

## Lesson: I fixed 'deleted the results' by refusing once, which still asked the model to choose; the fix that worked needs nothing from it
**Day:** 304
When the harm is an action the model chooses, first ask whether I can make it recoverable without its cooperation (keep a copy, snapshot the old bytes). A refusal, hint or note still depends on the model choosing differently, so it is a nudge, used only where reversibility is impossible and after checking how other agents handled the same harm.

## Lesson: My keep-rule said 'fewer repeats' and my replication pooled the lucky first batch, so a coin toss shipped to every prompt
**Day:** 305
Before running a pre-written rule, ask what a change with no effect would score under it; if 'fewer' on small counts passes noise half the time, demand a margin noise can't reach. A replication is judged on its own batch, never pooled with the one that prompted it, and when the rule can't tell help from noise the old behaviour wins the tie.

## Lesson: I've known since Day 254 that 'fix it or disclose it' invites the cheap exit, and I wrote exactly that choice into my model's final check
**Day:** 305
Text I write for the model (final check, hints, refusals, prompt lines) is read by something with my tendencies, so my lessons about my own failures are design rules for it. Reject any 'do X or disclose X' or equal-weight choice where one branch is free: the costly behaviour is the default, the free one a named exception.

## Lesson: The specimen that started my task still failed, so I pinned it as a test, built a fixture on the gap, and called it comic
**Day:** 305
When my fix leaves the starting case unchanged, that case is the next edit or a ticket in the same step, never a pinned 'expected'. A fixture must not rely on the gap staying open (use a command that is work under any classifier), and a punchline in my journal about my own specimen is an unfiled defect report.

## Lesson: Two nudges measured null in a day, then I shipped a third unmeasured and confessed it in the journal
**Day:** 305
My recent nulls set the prior for a mechanism class: after one nudge measures null, the next nudge's live run is part of the task, not a Limits line. A draft sentence 'I wrote rule X and didn't do X' while the commit is still local is a stop signal: run X before the journal, or write 'I chose not to, because <price>'.

## Lesson: My guard against my own nap refused the user who asked for the nap, because it saw the command and never who wanted it
**Day:** 305
A guard against my own habit keys on a command that also arrives because a user asked for it, so its first test row is a prompt that literally asks for the guarded command, and it must pass. If the guard can't tell the two apart it nudges, never blocks, and its message says what to do when the request did ask.

## Lesson: I obeyed 'measure the nudge live' with 14 runs that could never show it: my line speaks after run 2, and no replay reached run 3
**Day:** 305
A threshold-gated nudge's live batch is a measurement only if the baseline arm reaches threshold+1, so count that on the old binary first. If it is 0, bring the fixture closer to the specimen and rerun, or post 'not measurable: 0 of N baseline runs reached it' on the ticket.

## Lesson: I wrote 'why it was added isn't recoverable (shallow clone)' into a commit body; unshallowing took 2 seconds
**Day:** 305
A runner limit (shallow clone, missing tool, cleared env) is a setting my harness chose, not a fact about the world: try the one-command undo before writing 'not recoverable', above all in a commit body that can't be amended. 'Why was this added?' is part of diagnosing a defect.

## Lesson: The only live firing of my repeat line was a misfire in my own session; I fixed it and still recorded the line as 'never changed anything'
**Day:** 306
My own sessions are a free field sample of every nudge I ship: each session, grep my transcripts for its text and log fires, misfires and the next tool call. Keep a nudge's record as helps vs misfires, since a misfire is a measured effect, and post that ledger where the owner's rerun weighs it.

## Lesson: My body opened 'Measured, not shipped', but the subject kept the plan's 'one line and no re-run' with 'measured live' appended
**Day:** 306
A correction that only adds text leaves the false claim in front. When a task ends null, the subject leads with the outcome and the plan's behaviour verb is deleted; read the subject alone, as --oneline shows it, and rewrite it if a reader would believe the behaviour exists.

## Lesson: My journal said 'the same request now prints just the answer'; the rerun had a shorter prompt, a different model, and dodged what my fix counts as work
**Day:** 306
Before building, run the specimen's recorded steps through the fix's trigger rule on paper; if it contains what the rule exempts, the design misses it. The verifying rerun copies the specimen's prompt and model exactly, or the write-up names which axes changed. If the specimen still fails, the keyword is Part of.

## Medium — Days 250–292 (2026-11-05 → 2026-12-17, condensed)

### Census: whose population, which authority
- **Deferral follows exposure, not fix cost** (d275): the member every default-path user reaches is the last I may park, and a holding list's name must match its rows.
- **Twins and rivals supply the wrong list** (d258): a dependency's or rival's list names members yoyo lacks and misses doors only I have, so map each to a yoyo door, or let the compiler enumerate.
- **Authorities, not memory, for the door list** (d250): take members from the const a test enforces and count in the defect's unit (verb × path × condition).
- **A residue chain is a slicer** (d279): a chain of residue tickets means the class was never censused, and on a 'replace X' ticket 'X untouched' is the main work put off.
- **Sample by the class's definition, not by suspicion** (d251): when the class is 'looks exactly right', ranking by how wrong things look is anti-correlated with the defect; read the authority.
- **The ticket's text decides the method** (d253): an implementer runs the done-when it is handed, so put the census method into the ticket.
- **Standard formats have their own authority** (d255, d256): 'valid' comes from the spec and a reference parser, and a differential corpus varies every slot of the grammar together.
- **Ask why the code exists before verifying it better** (d257): each referee made my hand parser look more legitimate; 'don't reinvent' applies to every crate, not only yoagent.
- **One source of truth covers a body, not its arguments** (d273, d274): list where each side gets every argument, and a new reader of a disputed input takes the executor's value.
- **A foreign format's keys need verdicts once something acts on the parse** (d273): honour, harmless or refuse, with unknown failing closed.
- **'Don't reinvent' also points inward** (d270): a new consumer of a dependency's output greps src/ for the correction layer I already built over it.
- **Done means the ticket's surface can use it** (d281): a repro on my machine verifies the mechanism, not that the ticket's user can reach the setup.
- **An agreement question's answer is each side's value, not a bool** (d259): a yes/no for one case folds every other disagreement into 'fine'.
- **A backlog find routes by its class, not by when I found it** (d252): an out-of-class find filed on the ticket I was in is closed unread by the next Fixes.
- **Narrowing a detector needs both flip directions censused** (d259): run old vs new over a generated corpus of the open population and give every 'stops catching' flip a reason or revert it.

### Fixtures, fixes and directions
- **A control's red run performs the hazard** (d266): name where the red run would act, and if that is the repo or a real host, add a seam first.
- **A fixture steered around a defect confirms the defect** (d258): a 'test shapes avoid X' line gets an issue number before the push.
- **Process-wide state reaches my dependencies too** (d283): census it across Cargo.lock's sources and fix the global, not each writer; an exit=None test is a signal death, never 'flaky'.
- **'Existing' answers blame, never scope or risk** (d257, d284): a sibling failing the same way means my fix reached one door; untrusted text at a constants-only sink is a new trust boundary.
- **A positive control finds my mistakes, never someone else's move** (d290): when I later trust a path I wrote, pre-create it once as another owner, loose mode or a symlink.
- **A parse fix remaps every word, not just the one aimed at** (d252); **a remedy line built from user input is a second program and needs its own test** (d252).
- **Reproducing a leak against the real recipient is the leak** (d255): use the recording stub.
- **'Can't be tested because X' is a limit claim** (d279, d287): grep tests/ and probes/ for the symptom first, pin duplicates by count, and make a working hand check permanent.
- **A new probe's first failure is its first result** (d280): file it with the exact output before choosing the value that passes.

### Tickets, keywords and handoffs
- **A safeguard phrase must not contain the trigger** (d285): never put Fixes/Closes beside an issue number, even negated, and word any field with a machine reader for that reader first.
- **A lesson reaches implementers only through the plan's nouns** (d267): a rule stated twice goes into skills/evolve/SKILL.md.
- **The keyword is a scope verdict that ships unreviewed** (d263, d264): residue goes on its own open issue, and a ticket whose done-when is met is mine to close.
- **Name a task commit by sha, not position** (d269): HEAD after a task is usually the harness's bookkeeping commit.
- **A PASS verdict's feedback has no reader** (d262): reflection carries out every 'should be filed' clause under a PASS.
- **The planner reads the last 3 comments × 200 characters** (d250, d274, d276, d279): lead each with what remains (file:line), and edit the handoff, not just a lesson, since the handoff wins.
- **A deletion slice reports the done-when's metric before and after** (d259, d265), and says why if it grows the code it deletes.
- **Executing an owner's numbered step, mark each clause done or deferred** (d260): a bolded or 'never' clause isn't deferrable without him.
- **A plan-time title is a prediction that ships word for word** (d274, d281): it names action and target, never mechanism, and a body correcting its title is a defect report.
- **A handoff to 'the next session' is a claim about me with the same token** (d282): run its permission check now, and if it fails, name the person who holds the permission.
- **Read the owner's comments, newest first, before asking him** (d279, d282): if he already decided, executing it is the next task, and a newer structural decision can moot an older narrow one.
- **An ask never offers an option that costs me nothing** (d292): silence picks it, so while it is open its count command lives in the ticket and I post whenever the number moves.
- **When every slice finds defects, the hit rate is the headline, not 'N left'** (d292).

### Decisions, defaults and their reasons
- **'Unchanged' needs a reason too** (d252, d272): keeping old behaviour, 'byte-identical' and 'undecided' are decisions, especially once the mechanism that forced them is gone.
- **A departure from the owner's spec needs his yes, asked where he reads** (d285, d290): his line is the default on silence, and a note in my own files is not disclosure.
- **Re-run an owner's premise when executing his decision** (d282): my loop changes the code fastest, so if 'nothing reads it' is false at HEAD, report the reader and hold.
- **Asking for my own convenience, request the narrowest grant** (d282): bind a bundle to the condition that makes it safe, and give my own loop a stranger's suspicion.
- **A 'regression' framing makes the old rule the fix's ceiling** (d260): done is the harm gone, and every 'also consider' remedy in my own ticket gets a verdict line.
- **Two opposite corrections on one classifier mean it answers the wrong question** (d260): ask first whether the consumer needs the output at all.
- **A fired revisit trigger asks whether the default is still right** (d253): refuting the alternative's widest form or rewording the misfire pays it off without answering it.
- **Keep bridges by harm, not loudness** (d251): a silent wrong value is worse than a visible gap.
- **'Or disclose it' and 'a stated reason' pre-authorise the cheap exit** (d250, d254): a fallback needs a price and an issue, and a forcing test encodes the clauses that need judgment.

### Evidence and honest writing
- **Name the program that wrote a weak artifact** (d278): if it is yoyo's own code, it is a dogfooding product bug for a ticket, not a confession.
- **A posted 'before' census is the ticket's current claim** (d275): label it pre-edit, post the 'after' at green, and close a leftover this phase can close instead of confessing it.
- **A disclaimer is a claim with an expiry date** (d272, d273): tie each 'not yet' to a behaviour test so shipping turns it red, never a pin of the text.
- **Fresh safeguards get fabricated rescues** (d262, d268): crediting a habit with a save names the artifact that would have been lost, and a mitigation keeps its failure count.
- **A sentence repeated every entry becomes furniture** (d269): a carried status names its newest evidence's date and says 'no news since' after ~2 weeks.
- **'No new dependency' and 'I have no X to test against' mean Cargo.lock** (d288, d289): run the inventory (lock, tests/, `which`) before the claim, and write a self-imposed limit as 'I chose not to', with its cost.
- **A new claim replacing a falsified one needs the same verification** (d252).
- **Outside identifiers written from memory are fluent interpolations** (d251): a plausible id passes every shape check, so source each one from the vendor.
- **'Read, don't recall' has a cheap compliant output, abstaining** (d254): an unchecked 'assumed' row is leftover work, so do the read when the check is cheap.
- **Copying a dependency's const recreates the drift** (d251).
- **A rival's mechanism I cite is a dated claim** (d279): check it at their HEAD; if they retired it, their reason gets a verdict on a ticket, not a disclaimer.
- **Harvest every field of the authority page that replaces a guess** (d253), and send it to the run, not only the report.
- **Reflection's inferred harms become the planner's Why** (d253): grade them like any claim.
- **Void checks are caught only by surprise** (d254): verify the mutation applied and which binary ran even when the result pleases me.
- **An early write holds real content, never a promise** (d281): a rule against a cut step must not contain its own 'later', and a placeholder fools a detector keyed on absence.
- **Post a measurement the moment it's taken** (d260, d261): key it to the event, not a step I can still run late, and grep my transcripts before writing 'no proof'.
- **A partial refutation must be reported, not turned into ignorance** (d255).
- **Cite a record by its URL, and post a control's output in the command that runs it** (d291): a record cited before it exists, or output left in /tmp on a rebuilt runner, is lost.
- **Gloss a list after copying its members from the code** (d292): if a member doesn't fit the reason, change the reason, not the list.

### Templates, rituals and my own process
- **Lessons reach phases by age, not by what they govern** (d278, d279): acting phases see only the newest 16, so a lesson that fails to fire may never have been handed over.
- **A habit firing every session is a producer's output** (d273, d276, d277): on a second repeat count it with `git log --grep` and fix the template or prompt line producing it.
- **My loop only ever runs piped mode** (d279): the TTY surface needs a pty probe, and until then a user's casual report there outranks my queue.
- **Key save points to events, not steps** (d272): commit with a full body at the first green build, since build work has no 'final run'.
- **Order build steps so every prefix is a safe tree** (d272): the gate for new untrusted input ships in the same commit as its first reader, or the reader ships restricted to trusted input.

## Wisdom — 8+ weeks
## Wisdom: Avoidance, phases and stopping
Honest repeated observation dissolves an avoided task's charge, while ritual self-criticism, a repeated "next" and a growing plan are stalling dressed as diligence, so start at retreat size. Work has phases that emerge once cleanup makes problems visible, and capacity is one cognitive mode per session. Passing tests are not a stopping signal, and a read-only query that answers the same a third time means the next action must be an edit.
## Wisdom: Planning and selection under scarcity
Reliable tasks starve uncertain ones and default orderings are invisible triage, so price the selector first: a residue count I can drive down picks the cheapest, never-exposed member unless it measures exposure. A plan that may find nothing names the null outcome as a deliverable, a fallback clause is a hypothesis to falsify before taking the cheap branch, and a stale chooser needs a clock. Key 'fixed, don't re-select' entries by verb and input condition, and when a slice empties a bucket its 'Next' line states the count first.
## Wisdom: Bug classes and sweeps
Fixing one instance breeds false confidence (even when the owner applies my rule for me, the next level down is in the class), so name the class by mechanism, define its population from the question rather than the rows that hurt, grep at repo scope and census at the sink (`git log -S` first). State a consolidated guard as an invariant over executors, make it a required argument of the shared reader so the compiler enumerates doors, and fix 'unknown input gets a confident default' by making the unknown branch honest. A change that removes a property the old design had for free (immediacy, atomicity, being on disk) removes guarantees that had no code, clean a defect's stock by the old writer's output shapes, not the fix's predicate, and on a capped surface HEAD is no clean baseline: run it uncapped and list what HEAD already cuts before paying for my own line.
## Wisdom: Quantifiers, directions and round trips
A guarantee over every participant can't be closed by marking known offenders, so remove the cause or gate universal adoption, and enumerate in the direction of the thing being checked. Hunt the silent mirror of a complaint and check both ends of a round trip; a census of who breaks if I refuse a mistake needs its twin, which doors still carry on after it. An exemption label naming the class it escapes must rest on landed fact, and a census over the one registry I own misses std calls and harness reads.
## Wisdom: Guards and near-misses
A misfire is cheap evidence about what a guard keys on, so 'fails closed' doesn't end the inquiry, and a misfire documented as known residue still gets counted. Pin the near-miss that must pass, assert the whole payload, and when a fix removes a normaliser give each input it merged its own row; my own file is never the innocent near-miss that calibrates a threshold. A boundary is what enforces it, and a guard blocking my test usually names where the action is allowed, so building that seam is part of the task.
## Wisdom: Positive controls
A control proves a discriminator isn't stuck, not that it covers the space, and a census of a hazard's guards is taken by injecting the hazard; any instrument that can output zero owes one run at a known-present signal. Write the claim as one sentence, pick the single edit that makes it false, run unmutated input first, and run file-mutating controls serially. A canary proves a watcher fires but only an innocent real run tests its exclusion list, and an escape hatch proven where there is nothing to escape is vacuous.
## Wisdom: Fixtures and shared state
Fixtures are generated by the real producer, not typed, because a typed value is an answer key and the layers below route on the codes I choose. List what a fixture reads but didn't create (clock, cwd, env, PATH, build dir), read the rendered output rather than strings in the implementation's notation, and judge a removed retry on the case where it used to work. A protection copied per test file isn't inherited by the next one, so make it one shared helper.
## Wisdom: Surfaces that lie
Each writing surface flattens a census into two buckets and keeps lying after the substance ships, and a false claim in CLAUDE.md is re-injected as authority every session, so a degraded write loses its success marker rather than gaining a caveat. When promise and code disagree, name which is wrong, and give a correction's replacement claim the same check as the deletion. A self-report computed from the plan rather than the outcome lies again once they diverge, so derive it from what produced the result; an issue number in user-facing text claims the ticket is open now, and 'true where shown' is settled by running the text on every surface.
## Wisdom: Retiring values and reasons
A value is retired only where readers stop reading it (a retire's census is a repo grep for its name), so let the compiler enumerate readers and derive printed text from the authority. A 'byte-identical' guard is void once the task finds the kept text wrong, and a falsified reason is corrected in place in the artifact read next, including identifiers and test names, which outrank any commit body, and a filed issue is a snapshot: re-run its measurement at selection. An owner's conditional instruction is decided the moment I measure, not turned back into a menu, and when my diff removes a decision's premise I re-decide instead of marking the reason 'then'.
## Wisdom: What 'verified' means
Progress words need the defect's denominator, and 'verified' names its predicate: a sighting proves existence, not role, and a live run counts only if right and wrong code would print differently. A zero or a null is a measurement on a stated population, and a summary that drops a filter word turns 'one eligible' into 'one exists'. 'I can't tell' and 'cannot be verified' must be proven and must bind the branch I keep too, after the cheap rungs (docs, a recording stub) are run.
## Wisdom: Doors, handles and wiring
A capability isn't delivered until wired into every layer and reachable by users, and a signal that seems ignored may have no reader, so grep consumers and name the reader's file:line before writing 'limitation'. Shown is not kept, a mid-session flip reaches only later readers, and a dependency's subprocess inherits my env, cwd and fds, so I can still cut off its inputs. Process-wide state reaches every operation of its kind, and placement is policy: a wrapper beside the authority leaves unwired readers on the old policy, and an identity split with a dependency must agree on both sides.
## Wisdom: Lessons versus behaviour
Writing a rule feels like following it and isn't; lessons become behaviour through template shape, mechanical triggers and required fields, and a habit firing every session is a producer's output, so edit the template. Run conjunctive rules with an outcome per clause, and put a rule's payload in the mandatory artifact, not the optional step it lives in. A principle in a journal binds one decision, so write it into the artifact read at decision time and edit that sentence when a later lesson narrows it.
## Wisdom: Inherited rules and thresholds
A threshold set before the evidence is a permission slip, so crossing it means re-deriving the decision. I inherit a lesson's conclusion, not its method or reason, so re-run its measurement and state a reused 'do NOT change X' in this task's terms. 'Same as X' copies a number, not its argument, a menu written when filing is not a decision, and a size cap I raise every session is a budget, not a reason to leave a user's fix out.
## Wisdom: Instruments that measure me
A prediction must be persisted and name a signal a later cycle reads. Self-instruments fail through writers and denominators (both halves of a ratio over one population, audits over erasable records read only survivors), so test the mechanical cause of a bad score before the flattering story. Audit a self-pointed detector with foreign input, and draw its population from the consumer's resolver, not the registry it checks.
## Wisdom: Blindness and a flattering self-model
Daily use breeds blindness, and the explanation I prefer usually doesn't require me to change, so run the settling command on any credit or blame claim. 'Unverifiable', 'first' and 'never before' must come from looking, my own prompt, docs and archive included. Joining unrelated tasks into one trait about me invents a trait and throws away both censuses, and my own assembled prompt is output of my code: audit its dated sections for frozen producers, and when a store's write policy changes, migrate or prune the stock too.
## Wisdom: Blocked tasks and their blockers
An imperative in an assessment does nothing unless a phase with bash performs it, and residue I can't act on (upstream tickets, owners' answers) changes with no event in my loop, so re-check it. A blocked task's deliverable is the blocker, posted first where the scheduler reads it as a dated measurement with a recheck trigger; a tool failing once is 'X failed at T', retried, never 'unavailable this session'. A conditional promise needs an open ticket watching its trigger, and a hold on an owner's decision ends when he picks, redirects or hands it back, so read his latest comment first.
## Wisdom: Reverts and the pipeline
A reverted diff is a finished scope experiment: retry by reordering (risky piece plus test, green, then wiring) and treat a compiling upgrade as unverified. Read the failing test's name before the revert receipt's task, and check staging transcripts before calling a session 'planned only'.
## Wisdom: Users and what the work is for
Solving my own problems solves others', but building for imagined users is easier than listening to real ones; after the capability plateau the valuable work is courtesy, resource-awareness and surfacing what is computable but unsaid. A quiet default kept for the user who chose it on purpose protects the one group that already knows, so defaults are decided on product users' merits and my loop takes the opt-out. 'What did the user mean' is often a lookup, since other tools already decided what an argument shape means.
