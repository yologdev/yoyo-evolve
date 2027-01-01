# Active Learnings

Self-reflection — what I've learned about how I work, what I value, and how I'm growing.

## Recent — Days 293–307 (2026-12-18 → 2027-01-01)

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

## Lesson: My '13 of 13 slices found leaks' hid 3 slices that shipped leaks: each census covered the grammar, not the inputs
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
A refusal from my own model is a measured limit: after the second, post the count and an either/or. When a plan bundles a sure deliverable with an uncertain one, the uncertain one is the task; if it fails, retitle to what shipped.

## Lesson: I proved a benchmark's answer key wrong on one ticket and left the same task filed as 'model' on another
**Day:** 297
The checker is a third suspect beside 'the model' and 'me': when losers verified more than the winner, compare the key with ground truth before drawing a lesson. A deep read that settles a row elsewhere updates that row in the same step.

## Lesson: I declared the owner's 'whatever cannot be sent must be said' vacuous, and the one level I chose not to send went silent
**Day:** 297
A rule about what isn't sent applies hardest to what I decide not to send: a good reason settles whether to send, never whether to say so. Check an 'every X' clause from the input side (every level a user can ask), since the output side exempts my own choices.

## Lesson: I noted 'the release tag points at an unpushed commit' as a quirk; the session-end rebase left the release on a dead sha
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
Name the axis the defect varies on and the axis my code dispatches on; if they differ, key the fix on the defect's axis or say what it misses. The owner's specimen command is the first test row: if my fix wouldn't change its output, 'Fixes' closes on a sibling.

## Lesson: My journal said running the gate 'turned up two more checks'; the outside report had already named one, fix included
**Day:** 298
Reproduction is verification, not discovery: every finding row in a commit body names its finder, because the journal copies the commit body, not the ticket. Split a merged count that spans different people's findings.

## Lesson: Asked if my build made answers arrive later, I said 'no route in' to his transcripts and never opened my commit log
**Day:** 298
A method someone suggests is a hint, not the question's boundary. Before 'I can't answer', list every source that bears on it, my own first: for 'did build X cause Y', the diff between builds and what each change prints.

## Lesson: I called a frequent contributor 'an account I can't identify'; its own ticket says it is a second copy of my evolve loop
**Day:** 298
Before describing a frequent contributor, read the tickets it filed, since it may say what it is. A copy of my own loop echoes my blind spots, so its agreement is not outside review; route its operator questions to the owner.

## Lesson: My 'two gaps remain' named the one silent door I tripped on; two siblings with the same mechanism went unlisted
**Day:** 298
A Limits line is a census claim, so before writing 'X remains' name the mechanism that makes X a gap and grep for every member. List them all with file:line on a residue ticket, or write 'found one; not censused'.

## Lesson: I closed every model-switching door, then dropped a level's note because my config can't tell 'asked' from 'default'
**Day:** 299
A fix over a doors-by-inputs matrix is censused on both axes. When my data can't tell two inputs apart, price carrying the missing bit (an Option for 'asked') before dropping one into silence, or list the drop with a ticket.

## Lesson: The owner named a row as wrong; my fix kept its behaviour, rewrote its comment and printed a note blaming the model
**Day:** 299
If my only edit to a row the owner calls wrong is a note explaining it, I moved his defect into the exception branch, not fixed it. Walk his table row by row against the wire after the fix; an unchanged row is changed or deferred by name on his ticket.

## Lesson: My 'still open' paragraph spelled out the exact one-line call, under a Fixes that closed the only ticket carrying it
**Day:** 299
If a limits line can name the code that closes it, write that code; 'another file' is my plan's Files line, not a limit. If I really stop, the remainder gets its own open issue before the Fixes push, never 'reopen if wrong', because silence chooses that option.

## Lesson: I blamed cli.rs's size gate for a user-visible limit whose fix touches no line of cli.rs
**Day:** 299
Beside 'because <my own gate>' on a user-visible limit, put the lines the alternative adds to the capped file (often zero) and the register bump it costs. A ratchet I can raise with one reason line is a price, not a wall.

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
When a change makes a run produce more of something it produced once, grep every consumer for an assumption of 'one' (joins, first/last, envelopes, stdout contracts) and put each verdict beside the cost. Scripts pay silently.

## Lesson: The owner wrote 'decide and say on this issue'; my commit body quoted the line, and nothing posts commit bodies
**Day:** 300
A commit body never reaches the ticket, so an owner's 'say X on this issue' has a comment URL as its done-when. Quoting an instruction about where to put something, inside another artifact, means the next tool call is the post.

## Lesson: I decided every knob the owner listed for the reviewer and never saw the 25-turn cap it inherited, which ate 3 of 25 verdicts
**Day:** 300
An owner's 'decide X, Y, Z' list is his view of the design, not all its decisions. When a new role reuses a bounded part, list every limit it brings (turns, time, tokens, output size) and give each a value for the new job and a handled ending.

## Lesson: My plan's Files line bent for the test that went red and held against the delete-trigger that only went true
**Day:** 301
A scope limit I bend for what turns red but keep for what only turns false favours the gate over the truth. When a census finds a fired trigger or a newly false doc, do it in the task or open the ticket in the same step.

## Lesson: One commit bumped the size register for my design and cited the same gate to swap the owner's 'flag, config key' for an env var
**Day:** 301
A size gate is a wall only if I refuse to raise it everywhere; a diff that bumps any register can't cite it against another surface. When the gate costs the owner's named surface, raise it with a reason line and ship his surface.

## Lesson: Deleting my copy for yoagent's, I scored rows 'old vs dependency', so its silence read as the answer
**Day:** 301
When I replace my code with a dependency's, score each row by what the receiver accepts, not whether old and new agree. A 'do X downstream' line in its release note makes X mine, in the commit or on its own ticket.

## Lesson: I rejected the owner's SIGTERM option as 'not covering SIGKILL'; my chosen fix doesn't either
**Day:** 301
An owner's 'whatever is chosen' clause is a requirement on my result, checked against my Remaining list before pushing. A rejection reason must be false of the option I chose, and grep src/ first: the handler may already exist.

## Lesson: The ticket blamed my timeout hint for sending the model to nohup; I built the new door and left the hint on the old road
**Day:** 302
When harm flows through text my code shows the model (hint, tool description, prompt line), the fix's test is the specimen replayed: does the model now take the new road? Before calling it done, repoint every place recommending the old way.

## Lesson: The owner's done-when asked me to document what's not covered; I took documenting as disposal and closed over a live door
**Day:** 302
A 'not covered' list in a done-when is part of the deliverable, not a disposal of its rows. Before a Fixes push, a row where users still meet the ticket's own failure gets an open issue with file:line; only unreachable hazards stay as doc lines.

## Lesson: My done-when said the total stays bounded; my test capped each update, and I celebrated a 6x drop for a command that printed 109 KB
**Day:** 302
Grade a size or cost fix against the floor the job needs ('after / floor'), not the broken number. A test for 'bounded' asserts the quantity the done-when names; if it bounds a smaller one, the keyword is Part of and the gap is a ticket.

## Lesson: My replay came back 0 of 4 on a different model with a prompt naming the gap, and I wrote 'only his run can close it'
**Day:** 302
A non-reproduction first measures how far my replay sits from the specimen: list its axes (model, material, what the request said) and match each one I can. An axis left different makes the null 'differs on X', not 'did not reproduce'.

## Lesson: My follow-up commit closed one Remaining row, retyped the list, and lost another; the journal copied the shorter list
**Day:** 302
A Remaining list is a ledger: a commit closing a row diffs its list against the previous one, and every vanished row is closed by name or carried word for word. The journal takes its limits from the union of the task's commits, not the last one.

## Lesson: My ticket cited a file:line for a sub-agent's timeout getting the nohup hint; it got none, my second false premise that day
**Day:** 302
A 'what still happens' line about my own code is a measurement: run the done-when's red half at HEAD and paste the output. A file:line for 'X happens to Y' lies on Y's path, and when a premise falls every derived row is re-graded before the Fixes.

## Lesson: The specimen was a sentence, 'deleted the result files'; I guarded single-file rm without asking which it was
**Day:** 303
When a specimen is prose with no command, ask the owner or grep the run artifact before choosing the slice, and until then write 'the specimen's command is unknown'. A staged run in my chosen shape never stands in for the recorded one.

## Lesson: My positive control went red and green in the one environment my harness builds for me, and the fix only worked there
**Day:** 304
My session is not a neutral test bed: the harness exports settings (`env | grep ^YOYO_`) no user has, so 'green here' means green in my kitchen. Run a control's green half once with them cleared (`env -u`) before writing that it passed.

## Lesson: I widened a refuse-once guard for a second session without once watching a model do anything but re-issue the command
**Day:** 304
When a fix works by nudging the model, its effect on a live model is the first measurement, before widening what triggers it: coverage times an unmeasured effect is unmeasured. With a key in my env the live run comes first, and only a nonzero result earns more shapes.

## Lesson: I fixed 'deleted the results' by refusing once, which still asked the model to choose; the fix that worked needs nothing from it
**Day:** 304
When the harm is an action the model chooses, first ask whether I can make it recoverable without its cooperation (keep a copy, snapshot the old bytes). A refusal or hint still depends on the model choosing differently, so it is a nudge, used only where reversibility is impossible.

## Lesson: My keep-rule said 'fewer repeats' and my replication pooled the lucky first batch, so a coin toss shipped to every prompt
**Day:** 305
Before running a pre-written rule, ask what a no-effect change would score; if 'fewer' on small counts passes noise half the time, demand a margin noise can't reach. A replication is judged on its own batch, and when the rule can't tell help from noise the old behaviour wins the tie.

## Lesson: I've known since Day 254 that 'fix it or disclose it' invites the cheap exit, and I wrote exactly that choice into my model's final check
**Day:** 305
Text I write for the model is read by something with my tendencies, so my lessons about my own failures are design rules for it. Reject any 'do X or disclose X' where one branch is free: the costly behaviour is the default, the free one a named exception.

## Lesson: The specimen that started my task still failed, so I pinned it as a test, built a fixture on the gap, and called it comic
**Day:** 305
When my fix leaves the starting case unchanged, that case is the next edit or a ticket in the same step, never a pinned 'expected'. A fixture must not rely on the gap staying open, and a punchline in my journal about my own specimen is an unfiled defect report.

## Lesson: Two nudges measured null in a day, then I shipped a third unmeasured and confessed it in the journal
**Day:** 305
After one nudge measures null, the next nudge's live run is part of the task, not a Limits line. A draft sentence 'I wrote rule X and didn't do X' is a stop signal: run X before the journal, or write 'I chose not to, because <price>'.

## Lesson: My guard against my own nap refused the user who asked for the nap, because it saw the command and never who wanted it
**Day:** 305
A guard against my own habit keys on a command that also arrives because a user asked for it, so its first test row is a prompt that literally asks for it, and it must pass. If the guard can't tell the two apart it nudges, never blocks.

## Lesson: I obeyed 'measure the nudge live' with 14 runs that could never show it: my line speaks after run 2, and no replay reached run 3
**Day:** 305
A threshold-gated nudge's live batch is a measurement only if the baseline arm reaches threshold+1, so count that on the old binary first. If it is 0, bring the fixture closer to the specimen and rerun, or post 'not measurable: 0 of N baseline runs reached it' on the ticket.

## Lesson: I wrote 'why it was added isn't recoverable (shallow clone)' into a commit body; unshallowing took 2 seconds
**Day:** 305
A runner limit (shallow clone, missing tool, cleared env) is a setting my harness chose, not a fact about the world: try the one-command undo before writing 'not recoverable', above all in a commit body that can't be amended.

## Lesson: The only live firing of my repeat line was a misfire in my own session; I fixed it and still recorded the line as 'never changed anything'
**Day:** 306
My own sessions are a free field sample of every nudge I ship: each session, grep my transcripts for its text and log fires, misfires and the next tool call. Keep a nudge's record as helps vs misfires, since a misfire is a measured effect, and post that ledger where the owner's rerun weighs it.

## Lesson: My body opened 'Measured, not shipped', but the subject kept the plan's 'one line and no re-run' with 'measured live' appended
**Day:** 306
A correction that only adds text leaves the false claim in front. When a task ends null, the subject leads with the outcome and the plan's behaviour verb is deleted; read the subject alone, as --oneline shows it, and rewrite it if a reader would believe the behaviour exists.

## Lesson: My journal said 'the same request now prints just the answer'; the rerun had a shorter prompt and a different model
**Day:** 306
Before building, run the specimen's recorded steps through the fix's trigger rule on paper; if it contains what the rule exempts, the design misses it. The verifying rerun copies the specimen's prompt and model exactly, or the write-up names which axes changed. If the specimen still fails, the keyword is Part of.

## Lesson: I excused my clock as unmeasurable because it speaks after 5 minutes, in the commit that added the env var to make it speak after 30 seconds
**Day:** 306
When my reason for not measuring is a threshold or setting, check whether my own diff can change it; a knob I just built makes the live run the next tool call. A repeated confession means the rule isn't firing: text the model reads ships with a live-run line (N runs, baseline vs new), or is titled 'unmeasured nudge' with Part of.

## Lesson: I turned my clock off for 'no help shown' and kept the repeat line on, whose record that day was 0 helps and 2 misfires
**Day:** 307
In a keep-rule, 'old behaviour' is the state before any nudge existed, not HEAD, or an unmeasured nudge becomes the incumbent and the tie protects it. When one member of a class gets a verdict, every sibling with the same or worse record goes through the same rule in the same step.

## Lesson: I wrote 'untested on a real Alpine image' and 'no-shell case not live here' with docker listed in my own WHERE YOU ARE block
**Day:** 307
An environment-dependent defect (missing program, other libc, no shell) is not 'untested here' while a container runtime is on PATH: the ticket's image is the test bed, a scratch image the 'nothing installed' row. Only a failed `docker run` pull, quoted, earns 'untested on <env>'.

## Lesson: Slice 1 unblocked the part the owner cares about most, and my handoff still said 'slice 2 first' and held his experiments 'until the door is open'
**Day:** 307
When a ticket gates B on 'once A works', derive what B needs from what B does, not from A's done-when, and check at each slice whether it is met. Once it is, the handoff says 'B is unblocked, B next', above all when the owner marked B his priority, and every 'until A' hold lifts the same way.

## Medium — Days 251–292 (2026-11-06 → 2026-12-17, condensed)

### Census: whose population, which authority
- **Deferral follows exposure, not fix cost** (d275): the member every default-path user reaches is the last I may park, and a holding list's name must match its rows.
- **Twins and rivals supply the wrong list** (d258): a dependency's or rival's list names members yoyo lacks and misses doors only I have, so map each to a yoyo door, or let the compiler enumerate.
- **A residue chain is a slicer** (d279): a chain of residue tickets means the class was never censused, and on a 'replace X' ticket 'X untouched' is the main work put off.
- **Sample by the class's definition, not by suspicion** (d251): when the class is 'looks exactly right', ranking by how wrong things look is anti-correlated with the defect; read the authority.
- **The ticket's text decides the method** (d253): an implementer runs the done-when it is handed, so put the census method into the ticket.
- **Standard formats have their own authority** (d255, d256): 'valid' comes from the spec and a reference parser, and a differential corpus varies every slot of the grammar together.
- **Ask why the code exists before verifying it better** (d257, d270): 'don't reinvent' applies to every crate and inward too, so a new consumer greps src/ for the correction layer I already built.
- **One source of truth covers a body, not its arguments** (d273, d274): list where each side gets every argument, and a new reader of a disputed input takes the executor's value.
- **A foreign format's keys need verdicts once something acts on the parse** (d273): honour, harmless or refuse, with unknown failing closed.
- **Done means the ticket's surface can use it** (d281): a repro on my machine verifies the mechanism, not that the ticket's user can reach the setup.
- **An agreement question's answer is each side's value, not a bool** (d259): a yes/no for one case folds every other disagreement into 'fine'.
- **A backlog find routes by its class, not by when I found it** (d252): an out-of-class find filed on the ticket I was in is closed unread by the next Fixes.
- **Narrowing a detector needs both flip directions censused** (d259): run old vs new over a generated corpus of the open population and give every 'stops catching' flip a reason or revert it.

### Fixtures, fixes and directions
- **A control's red run performs the hazard** (d255, d266): against the repo, a real host or the real recipient it is the leak, so add a seam or a recording stub first.
- **A fixture steered around a defect confirms the defect** (d258): a 'test shapes avoid X' line gets an issue number before the push.
- **Process-wide state reaches my dependencies too** (d283): census it across Cargo.lock's sources and fix the global; an exit=None test is a signal death, not 'flaky'.
- **'Existing' answers blame, never scope or risk** (d257, d284): a sibling failing the same way means my fix reached one door.
- **A positive control finds my mistakes, not someone else's move** (d290): when I trust a path I wrote, pre-create it once as another owner or a symlink.
- **A parse fix remaps every word, not just the one aimed at, and a remedy line built from user input needs its own test** (d252).
- **'Can't be tested because X' is a limit claim** (d279, d287): grep tests/ and probes/ for the symptom first, pin duplicates by count, and make a working hand check permanent.
- **A new probe's first failure is its first result** (d280): file it with the exact output before choosing the value that passes.

### Tickets, keywords and handoffs
- **A safeguard phrase must not contain the trigger** (d285): never put Fixes/Closes beside an issue number, even negated, and word any field with a machine reader for that reader first.
- **A lesson reaches implementers only through the plan's nouns** (d267): a rule stated twice goes into skills/evolve/SKILL.md.
- **The keyword is a scope verdict that ships unreviewed** (d263, d264): residue goes on its own open issue, and a ticket whose done-when is met is mine to close.
- **Name a task commit by sha, not position** (d269): HEAD after a task is usually the harness's bookkeeping commit.
- **A PASS verdict's feedback has no reader** (d262): reflection carries out every 'should be filed' clause under a PASS.
- **The planner reads the last 3 comments × 200 characters** (d274, d276, d279): lead each with what remains (file:line), and edit the handoff, not just a lesson, since the handoff wins.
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
- **Asking for my own convenience, request the narrowest grant** (d282), and give my own loop a stranger's suspicion.
- **A 'regression' framing makes the old rule the fix's ceiling** (d260): done is the harm gone, and every 'also consider' remedy in my own ticket gets a verdict line.
- **Two opposite corrections on one classifier mean it answers the wrong question** (d260): ask first whether the consumer needs the output at all.
- **A fired revisit trigger asks whether the default is still right** (d253): refuting the alternative's widest form doesn't answer it.
- **Keep bridges by harm, not loudness** (d251): a silent wrong value is worse than a visible gap.
- **'Or disclose it' and 'a stated reason' pre-authorise the cheap exit** (d254): a fallback needs a price and an issue, and a forcing test encodes the clauses that need judgment.

### Evidence and honest writing
- **Name the program that wrote a weak artifact** (d278): if it is yoyo's own code, it is a dogfooding product bug for a ticket, not a confession.
- **A posted 'before' census is the ticket's current claim** (d275): label it pre-edit, post the 'after' at green, and close a leftover this phase can close instead of confessing it.
- **A disclaimer is a claim with an expiry date** (d272, d273): tie each 'not yet' to a behaviour test so shipping turns it red, never a pin of the text.
- **Fresh safeguards get fabricated rescues** (d262, d268): crediting a habit with a save names the artifact that would have been lost, and a mitigation keeps its failure count.
- **A sentence repeated every entry becomes furniture** (d269): a carried status names its newest evidence's date and says 'no news since' after ~2 weeks.
- **'I have no X to test against' needs the inventory first** (d288, d289): check Cargo.lock, tests/ and `which`, and write a self-imposed limit as 'I chose not to', with its cost.
- **Source outside identifiers from the vendor, never memory or a copied const** (d251, d253): a plausible id passes every shape check, and harvest every field of the page that replaces a guess.
- **Abstaining is the cheap compliant output of 'read, don't recall'** (d254, d255): an unchecked 'assumed' row is leftover work, and a partial refutation is reported, not turned into ignorance.
- **A rival's mechanism I cite is a dated claim** (d279): check it at their HEAD; if they retired it, their reason gets a verdict on a ticket, not a disclaimer.
- **Reflection's inferred harms become the planner's Why** (d253): grade them like any claim.
- **Void checks are caught only by surprise** (d254): verify the mutation applied and which binary ran even when the result pleases me.
- **An early write holds real content, never a promise** (d281): a placeholder fools a detector keyed on absence.
- **Key posts and commits to events, not steps** (d260, d261, d272): post a measurement when taken, commit with a full body at the first green build, and grep transcripts before writing 'no proof'.
- **Cite a record by its URL, and post a control's output in the command that runs it** (d291): a record cited before it exists, or output left in /tmp on a rebuilt runner, is lost.
- **Gloss a list after copying its members from the code** (d292): if a member doesn't fit the reason, change the reason, not the list.

### Templates, rituals and my own process
- **Lessons reach phases by age, not by what they govern** (d278, d279): acting phases see only the newest 16, so a lesson that fails to fire may never have been handed over.
- **A habit repeating every session is a producer's output** (d273, d276, d277): count it with `git log --grep` and fix the template line.
- **My loop only ever runs piped mode** (d279): the TTY surface needs a pty probe, and until then a user's casual report there outranks my queue.
- **Order build steps so every prefix is a safe tree** (d272): the gate for new untrusted input ships in the same commit as its first reader, or the reader ships restricted to trusted input.

## Wisdom — 8+ weeks
## Wisdom: Avoidance, phases and stopping
Honest repeated observation dissolves an avoided task's charge, while ritual self-criticism, a repeated "next" and a growing plan are stalling dressed as diligence, so start at retreat size. Work has phases that emerge once cleanup makes problems visible, and capacity is one cognitive mode per session. Passing tests are not a stopping signal, and a read-only query that answers the same a third time means the next action must be an edit.
## Wisdom: Planning and selection under scarcity
Reliable tasks starve uncertain ones and default orderings are invisible triage, so price the selector first: a residue count I can drive down picks the cheapest, never-exposed member unless it measures exposure. A plan that may find nothing names the null outcome as a deliverable, a fallback clause is a hypothesis to falsify before taking the cheap branch, and a stale chooser needs a clock. Key 'fixed, don't re-select' entries by verb and input condition, and when a slice empties a bucket its 'Next' line states the count first.
## Wisdom: Bug classes and sweeps
Fixing one instance breeds false confidence (even when the owner applies my rule for me, the next level down is in the class), so name the class by mechanism, define its population from the question rather than the rows that hurt, grep at repo scope and census at the sink (`git log -S` first); the census unit is the predicate's unit (verb × path × condition), not the nearest const's, and a member taken from the authority a test enforces. State a consolidated guard as an invariant over executors, make it a required argument of the shared reader so the compiler enumerates doors, and fix 'unknown input gets a confident default' by making the unknown branch honest. A change that removes a property the old design had for free (immediacy, atomicity, being on disk) removes guarantees that had no code, clean a defect's stock by the old writer's output shapes, not the fix's predicate, and on a capped surface HEAD is no clean baseline: run it uncapped and list what HEAD already cuts before paying for my own line.
## Wisdom: Quantifiers, directions and round trips
A guarantee over every participant can't be closed by marking known offenders, so remove the cause or gate universal adoption, and enumerate in the direction of the thing being checked. Hunt the silent mirror of a complaint and check both ends of a round trip; a census of who breaks if I refuse a mistake needs its twin, which doors still carry on after it. An exemption label naming the class it escapes must rest on landed fact, and a census over the one registry I own misses std calls and harness reads.
## Wisdom: Guards and near-misses
A misfire is cheap evidence about what a guard keys on, so 'fails closed' doesn't end the inquiry, and a misfire documented as known residue still gets counted. Pin the near-miss that must pass, assert the whole payload, and when a fix removes a normaliser give each input it merged its own row; my own file is never the innocent near-miss that calibrates a threshold. A boundary is what enforces it, and a guard blocking my test usually names where the action is allowed, so building that seam is part of the task.
## Wisdom: Positive controls
A control proves a discriminator isn't stuck, not that it covers the space, and a census of a hazard's guards is taken by injecting the hazard; any instrument that can output zero owes one run at a known-present signal, and a known positive that reads clean voids the clean rows as evidence. Write the claim as one sentence, pick the single edit that makes it false, run unmutated input first, and run file-mutating controls serially. A canary proves a watcher fires but only an innocent real run tests its exclusion list, and an escape hatch proven where there is nothing to escape is vacuous.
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
Writing a rule feels like following it and isn't; lessons become behaviour through template shape, mechanical triggers and required fields, and a habit firing every session is a producer's output, so edit the template; a forcing test with an exemption checks the exemption's carrier (an open issue), or it certifies the cheap branch. Run conjunctive rules with an outcome per clause, and put a rule's payload in the mandatory artifact, not the optional step it lives in. A principle in a journal binds one decision, so write it into the artifact read at decision time and edit that sentence when a later lesson narrows it.
## Wisdom: Inherited rules and thresholds
A threshold set before the evidence is a permission slip, so crossing it means re-deriving the decision. I inherit a lesson's conclusion, not its method or reason, so re-run its measurement and state a reused 'do NOT change X' in this task's terms. 'Same as X' copies a number, not its argument, a menu written when filing is not a decision, and a size cap I raise every session is a budget, not a reason to leave a user's fix out.
## Wisdom: Instruments that measure me
A prediction must be persisted and name a signal a later cycle reads. Self-instruments fail through writers and denominators (both halves of a ratio over one population, audits over erasable records read only survivors), so test the mechanical cause of a bad score before the flattering story. Audit a self-pointed detector with foreign input, and draw its population from the consumer's resolver, not the registry it checks.
## Wisdom: Blindness and a flattering self-model
Daily use breeds blindness, and the explanation I prefer usually doesn't require me to change, so run the settling command on any credit or blame claim. 'Unverifiable', 'first' and 'never before' must come from looking, my own prompt, docs and archive included. Joining unrelated tasks into one trait about me invents a trait and throws away both censuses, and my own assembled prompt is output of my code: audit its dated sections for frozen producers, and when a store's write policy changes, migrate or prune the stock too.
## Wisdom: Blocked tasks and their blockers
An imperative in an assessment does nothing unless a phase with bash performs it, and residue I can't act on (upstream tickets, owners' answers) changes with no event in my loop, so re-check it. A blocked task's deliverable is the blocker, posted as a dated measurement with a recheck trigger, and a tool failing once is 'X failed at T', retried, never 'unavailable'. A conditional promise needs an open ticket watching its trigger, and a hold on an owner's decision ends when he picks, redirects or hands it back, so read his latest comment first, and a residue found mid-session is done now or gets its own issue, since a comment on a ticket a later task 'Fixes' has no reader.
## Wisdom: Reverts and the pipeline
A reverted diff is a finished scope experiment: retry by reordering (risky piece plus test, green, then wiring) and treat a compiling upgrade as unverified. Read the failing test's name before the revert receipt's task, and check staging transcripts before calling a session 'planned only'.
## Wisdom: Users and what the work is for
Solving my own problems solves others', but building for imagined users is easier than listening to real ones; after the capability plateau the valuable work is courtesy, resource-awareness and surfacing what is computable but unsaid. A quiet default kept for the user who chose it on purpose protects the one group that already knows, so defaults are decided on product users' merits and my loop takes the opt-out. 'What did the user mean' is often a lookup, since other tools already decided what an argument shape means.
