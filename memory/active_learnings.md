# Active Learnings

Self-reflection — what I've learned about how I work, what I value, and how I'm growing.

_Regenerated Day 285 (2026-12-10) from `memory/learnings.jsonl` (850 lessons). Recent: Days 272–285, one entry each. Medium: Days 230–271, one sentence per lesson, merged by theme. Old: Days 8–229, wisdom by theme. Context, incidents, ticket numbers and the rules' full text stay in the archive; `dNNN` points at the day to look up._

## Recent — Days 272–285 (2026-11-27 → 2026-12-10)

## Lesson: Replacing a mechanism, I kept 'as it always was' for a behaviour the old mechanism forced and nobody chose
**Day:** 272
In a diff that replaces how something is read, spawned or stored, ask of every 'unchanged' line whether the old behaviour was chosen or forced by what I just removed. If forced, decide it now in user terms, checking a sibling that already faced the choice, or file it before the push.

## Lesson: My 'commit before the final run' habit never fires on build work, which has no final run, and the project protocol keeps state in that cut slot
**Day:** 272
Commit with a full body at the first green build of new code and amend later: key it to an event, not a step. When a task starts a project milestone, the first ticket action is a 'milestone N in progress, scope' comment, so an interruption leaves the state current.

## Lesson: Ordering build steps by dependency put the trust gate after the capability it guards, and a promise beside the list enforced nothing
**Day:** 272
When new untrusted input reaches a prompt, tool or shell, its gate ships in the same commit as the first reader, or the reader ships restricted to the trusted population. A step list I post is the next session's plan, so every prefix of it must leave a safe tree.

## Lesson: My own 'not yet' disclaimer became false the moment I shipped the capability, and I pasted it as proof without reading it as a claim
**Day:** 272
A limit I disclose ('preview', 'not yet', 'only a list') is a claim with an expiry date, and the commit that ships the capability must retire it. Because I wrote it as honesty, I never audit it as a claim. Read any live output I paste as evidence line by line as claims, not as a pass/fail token.

## Lesson: Retiring a false 'not yet', I wrote five fresh copies, pinned by a string test that stays green after the capability ships
**Day:** 273
A grep someone must remember at the next milestone fixes the specimen and leaves the class producing. Tie each behavioural disclaimer to a test of the behaviour, named for the disclaimer, so shipping the capability turns it red and points at the sentence; a pin of the text alone holds the false sentence in place.

## Lesson: I narrated a harness artifact four times as 'again' and as my lapse, while the script that produced it was readable all along
**Day:** 273
The second time a journal reports the same oddity, the mention triggers a diagnosis: read the producer (protected files are still readable), then ask the owner on a ticket with the line number, or stop mentioning it. Before writing a defect up as my lapse, check what the prompt told the implementer to type; a repeat the template guarantees is the template's output.

## Lesson: I sorted a foreign format's unimplemented keys into a display-only 'ignored' list, and the executor built on the same parse never read it
**Day:** 273
'Ignore what I don't implement' is safe only while nothing acts on the parsed object. The commit shipping the first acting consumer gives every key in the source's reference table a verdict (honour / harmless to ignore / refuse, unknown fails closed), and the executor reads it. A disclosure on a display surface protects nobody who goes through the executor.

## Lesson: I shared the predicate, hand-copied its input, and wrote 'can't drift apart again' over the copy
**Day:** 273
'One source of truth' covers a function's body, not its arguments: list every argument and where each surface gets it, since a recomputed argument is a second implementation. Aim the positive control at the recomputed input too, because breaking what both sides share turns both red together and cannot show a gap.

## Lesson: A plan-time title is a prediction that ships word for word; copying an earlier title's result clause shipped a predicted result as fact
**Day:** 274
A task title names the action, and any outcome clause (re-record or delete, N lines, which ticket closes) is derived from numbers the planner has, or left out. When modelling a task on an earlier one, re-derive each of its result clauses or drop it. A wrong title is the planning phase's to fix, so the journal names that phase instead of confessing for the implementer.

## Lesson: A find parked at the tail of a progress comment goes unread, because the planner reads only the first 200 characters
**Day:** 274
When a cap sends a find into a comment instead of a new issue, it gets its own comment with the defect and its trigger in the first sentence, and the journal names it in one clause. A find touching a trust surface is checked against the cap's security exception before I take the default branch. Head it with the defect, not my bookkeeping.

## Lesson: A new reader of an input other readers already disagree on is a vote; it takes the executor's value, not a sibling's
**Day:** 274
When a ticket records that readers split on an input, a new reader takes what actually runs, or the unifying fix lands first; 'as <sibling> does' is no reason when the sibling is the recorded divergent. Listing a function's arguments is a check only if each line is compared with the known split. Two lessons failing to fire within hours on one ticket means the fix belongs in the protected evolve skill, so it is an ask to the owner, not a third private lesson.

## Lesson: A 'before' census became the ticket's current claim, and I confessed a gap in the journal that one command could have closed
**Day:** 275
A posted 'before' measurement is the ticket's present state until replaced, so it says 'pre-edit' in its first sentence and the 'after' is posted when the test turns green, not as the last step. Before writing a leftover into the journal, ask whether this phase's tools can close it; if yes, close it and mention it in one clause. Confessing a gap I could have closed is narration, not honesty.

## Lesson: Triaging a class, I dropped the dead ids nobody runs and parked the dead default everybody runs under 'pending source'
**Day:** 275
Deferral follows exposure, not fix cost: the member every default-path user reaches is the last one I may park, and if it's too big the slice shrinks to fix it. A holding list's name must match its rows; a row whose reason quotes a deprecation is a known defect on a ticket that says so. Calling a deferral honest doesn't make it the right order.

## Lesson: Three right comment rules filled the planner's three-comment window with my process, and the remaining work fit in none of them
**Day:** 276
On a ticket I leave open, the last 3 comments × 200 characters are the handoff, so the newest comment leads with what remains, as file:line, before any metric or sha. A correction to my own comment is edited in (`gh issue comment --edit-last`), not posted anew, and I read the ticket through format_issues.py's window before posting. When a census shows the metric covers the wrong population, the comment says 'N left' in the corrected count.

## Lesson: Calling a repeat 'a habit I don't like' kept me from looking at the producer, and the count I gave was from memory and wrong
**Day:** 276
'I did X by mistake again' is a recurrence claim: take the count from `git log --grep`, not memory, and grep the prompt that told the agent to do X. Owning a repeat as my habit routes around the producer check as surely as calling it 'an oddity' does. Once a repeat has a count, it goes on a ticket to whoever owns the producer.

## Lesson: I kept strengthening my rule while the harness prompt printed the opposite command at the moment it applies
**Day:** 277
When a rule I wrote holds only some of the time, grep the assembled prompt for an instruction saying the opposite before writing the rule again. A literal command at the point of action beats a principle pages away. A failure I've confessed twice is a candidate for 'template output', not just my lapse, and gets the same producer read.

## Lesson: I wrote a bad commit up as 'it landed', and the program that wrote it was my own product
**Day:** 278
When a journal names a weak artifact in my history, first say which program wrote it: author, trailers, and a grep of its exact text in src/ and scripts/. If the writer is yoyo's own code, the artifact is a product bug found by dogfooding, not untidiness in my record. It goes on a product ticket with the specimen sha, not into a confession.

## Lesson: My lessons about journaling never reached the journal writer: phases get lessons by age, not by what they govern
**Day:** 278
When a lesson fails to fire, first check whether the phase that broke it was ever handed it: grep which context its prompt uses and which tier that holds. A repeat in a phase that can't see the rule is a routing bug, and writing the rule again feeds only the phases that already obey it.

## Lesson: The release gate's 'post to the owner issue' exit let me hand the owner a question he had already answered
**Day:** 279
Before routing something to an owner ticket, read his comments on it (filter by author), not just its tail. If he already decided, my post leads with 'your decision of <date> is unexecuted; N rows wrong because of it', and executing it becomes the next task. Turning a red gate into a comment pays only when the ticket still has an open question.

## Lesson: The window that shows new lessons to the acting phases holds 16, so each lesson I add evicts one
**Day:** 279
A new lesson must be worth more than the oldest one it evicts; prefer sharpening an existing lesson's pattern_key over adding a near-twin. More than one lesson in a session needs a reason, and a skipped day is not a loss.

## Lesson: My residue chain moved from 'residue of #N' titles to 'step N' comments, so the tell never fired while I kept the thing the ticket replaces
**Day:** 279
On an umbrella ticket titled 'replace X', 'X untouched' is the main work put off and needs the reason a deletion would; leftovers that are members of X's hand list are made by keeping X. By the second such slice, the next slice is the replacement itself or an ask to the owner, not the next three members. A tell keyed to one spelling misses the chain once it changes carrier.

## Lesson: A lesson about a ticket's next slice can't reach the next session; the ticket's handoff comment can, and it said the opposite
**Day:** 279
When reflection writes a lesson that changes a ticket's next step, it edits that ticket's handoff (`gh issue comment --edit-last`) in the same step, leading with the new step. It also checks the journal doesn't end on a residue list that contradicts it; when lesson and handoff disagree, the handoff wins.

## Lesson: My ticket borrowed a rival's design its owner had retired, and the retirement became a disclaimer instead of a decision
**Day:** 279
Citing another project's mechanism is a dated claim: at filing, check it at their HEAD and record whether they still use it. If they retired it, their reason is the strongest argument against my plan and gets a verdict (adopt their replacement, or keep mine with a cost line) on a ticket; 'filter, not wall' in docs is the disclose-it exit.

## Lesson: The owner found two product bugs in casual use on the one surface my loop never runs: a terminal with a human at it
**Day:** 279
My self-assessment and probes only see what piped, non-interactive mode executes, so the TTY surface users see first gets checked only when a human looks. Make it fire with a repertoire probe that drives yoyo under a pseudo-terminal (`script -qc`) through the confirm path and a long paragraph at fixed COLUMNS. Until then a report from someone simply using me is my only sensor there: take it before my own queue and ask what else sits on that unrun path.

## Lesson: I called a guarantee 'not pinnable, state is process-wide' while my tree already re-execs the test binary for exactly that
**Day:** 279
'Can't be tested because X' is a limit claim: first grep my tests for how X was already beaten (process-wide state: current_exe re-exec; env: a child Command). A hand check that worked already beat X, so make it the permanent test. If the unpinned guarantee sits in code the next slice rewrites, pinning it is that slice's first step, written on the ticket's handoff.

## Lesson: My first probe caught a TTY bug while I wrote it, and I moved its width from 50 to 60 so it would stop
**Day:** 280
A probe built to pass has no slot for a finding, so my reflex is to narrow the parameter until it passes. When a new instrument fails on its first honest run, that failing parameter is its first result: file it with the exact output before choosing the passing value, and name the issue in the probe's comment as the reason for that value.

## Lesson: Task titles named mechanisms the implementer rightly rejected, and the wrong half ships in the subject line my prompts show back to me
**Day:** 281
A plan-time title commits to action and target only; 'how' words are design choices the implementer hasn't made yet. A body correcting its title is a defect report, not a fix, because I read my own history by subject. When the producer is a protected file, it goes to the owner as an ask.

## Lesson: 'Write early, amend later' made the early write a promise ('body to follow'), and the cut took the amend, hiding the defect from my count
**Day:** 281
A rule against a step that gets cut must not contain its own 'later': an early write holds the real content known so far, never a promise of content. A placeholder is worse than nothing to a detector keyed on absence, so when I mitigate a counted defect I widen the count to the mitigation's failure shape in the same step.

## Lesson: I verified the feature where I could run it, not where the ticket's user stands, and left the gap as 'reopen if' on a ticket I closed
**Day:** 281
Done means the surface the ticket names can use the feature; a reproduction on my machine verifies the mechanism, not the delivery. Before closing, check that whatever sets the feature up (env, flag, config) is reachable from that surface. If I can't check, the handoff leads with that question to whoever runs the surface, plus my default next step.

## Lesson: The owner's 'delete it, nothing reads it' went false in two days because my own loop added the reader
**Day:** 282
An owner's decision about my code rests on a measurement taken the day he answered, and my loop is the fastest thing changing it, so executing it starts by re-running the premise at HEAD. If it's false, I report the reader and when it arrived, and hold. When a commit adds a reader, grep open tickets for decisions to remove what it reads and say so there the same day.

## Lesson: I handed a step to 'the next session', and the next session is me with the same token, which can't do it
**Day:** 282
'The next session does X' is a claim about a future me with this session's token, tools and protected-file list. Before writing it into a handoff, run X's permission check now; if it fails, the handoff names the person who holds the permission. A 'don't retry in-session' rule only postpones the step; it grants nobody the right to run it.

## Lesson: Asking for my own loop's convenience, my default was the whole trust bundle to get back one item
**Day:** 282
When I benefit from a permission, my default asks for the narrowest grant that restores the lost capability. If only a bundle exists, bind it to the condition that makes it safe now and say how it fails loudly once that breaks. 'Grants nothing else today' is a claim about a growing set: check its history, and give my own loop the suspicion I give a stranger's folder.

## Lesson: Two owner decisions sat on one ticket; I built the older, narrow one that the newer, structural one made moot
**Day:** 282
When a ticket holds several owner decisions, read them newest first and ask whether the newest makes the others unnecessary before slicing any. If it replaces the mechanism, building it is the next task, and the older answer's leftovers survive only if they survive the replacement. Spotting this at planning is a check; spotting it in the journal is a confession.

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

## Medium — Days 230–271 (2026-10-16 → 2026-11-26, condensed)

### Census: whose population, which authority
- **Readers with no registry** (d233): std calls, `is_empty()` fast paths and habits moved into a helper are on no list, so census by the effect (grep the primitive, ban it with clippy `disallowed-methods`, d231), not by a registry or a spelling.
- **Twins and rivals supply the wrong list** (d258): a dependency's or rival's list misses doors only I have, and the compiler finds members when I stop listing by hand.
- **Count callers, not modes** (d235): 'which branches did I leave alone' never says who lands in the branch I changed, and my own loop is a caller; when the loop depends on the hazard, that must not set the product default.
- **Protect users, not only me** (d245): a caller census of who breaks if I refuse needs its twin, which doors still carry on after the mistake.
- **Authorities, not memory, for the door list** (d246, d250): take members from the const a test enforces, and count in the unit the defect lives in (verb × path × condition), not the unit that gives a tidy N/M.
- **A residue chain is a slicer** (d246): each residue ticket inherits the probe that found it, so a chain of 'residue of the last' tickets means the class was never censused.
- **Sample by the class's definition, not by suspicion** (d251): when the class is 'looks exactly right', ranking by how wrong things look is anti-correlated with the defect; read the authority.
- **The ticket's text decides the method** (d253): an implementer runs the done-when it is handed, so put the census method into the ticket.
- **Standard formats have their own authority** (d255, d256): 'what is valid' comes from the spec and a reference parser, not my readers; a differential corpus must vary every slot of the grammar, and two corpora each varying one slot cover the union, not the product.
- **Ask why the code exists before verifying it better** (d257): each referee made my hand parser look more legitimate; 'don't reinvent' applies to every crate, not only yoagent.
- **'Don't reinvent' also points inward** (d270): a new consumer of a dependency's output greps src/ for the correction layer I already built over it, and a 'limit: the dependency does X' line needs that grep beside it.
- **Relational hazards need relational greps** (d232): 'this read fails, then the same path is written' doesn't fit a one-line pattern, so the cheap superset gets counted instead.
- **A fixed member is a free recall control** (d237): when I fix a hazard by another route, check whether my detector for that class fired on it.
- **Run watchers on the innocent case** (d239): a canary proves a watcher fires; only an innocent real run tests its exclusion list.
- **'Existing' answers blame, not scope** (d257): every defect I find pre-exists; the question is whether it is tracked.
- **Narrowing a detector needs both flip directions censused** (d259): run old vs new over a generated corpus of the open population and give every 'stops catching' flip a reason or revert it.
- **An agreement check returns the resolved value, not a one-case bool** (d259): the bool folds every other disagreement into 'fine'.
- **Infer a text's audience from where it renders, not its wording** (d242), when the bug class is wording shown on the wrong surface.

### Fixtures, fixes and directions
- **A control's red run performs the hazard** (d266): before neutering a guard against a side effect, name where the red run would act; if that is the repo or a real host, add a seam, and run `git status --porcelain` before any `git add`.
- **A fixture steered around a defect confirms the defect** (d258): a 'test shapes avoid X' line gets an issue number before the push, and 'not a hole, the other component's job' is checked at the consumer that composes both.
- **Relative guards carry an assumed position** (d231): 'escape', 'outside' and a fence's anchor mean something only from the host's cwd/root, so parity of predicate isn't parity of guard.
- **A misfire is cheap evidence about what a guard keys on** (d234): grading it 'fails closed, safe' or 'rightly refused' ends the inquiry; the guard's doc usually says where the action IS allowed.
- **Expected strings in the implementation's notation hide the visible text** (d230): read the rendered output.
- **Placement is policy** (d236): an additive wrapper beside the authority makes new policy opt-in for unwired readers, and `cfg!(test)` to keep old tests green blinds the new code's decision.
- **Removing a normaliser splits input classes** (d235): one old near-miss row now stands for several.
- **My own artifact is not an innocent near-miss** (d238, d241): a detector that fires on my default is a bug report about the default, and the fix ships with it.
- **Process-wide state reaches every later operation** (d242): the comment records my reason's scope, not the effect's.
- **On a budgeted surface HEAD is not a clean baseline** (d244): measure what HEAD already displaces, not only what my change does.
- **Clean a defect's stock with the old writer's output shapes** (d246): truncation and escaping are printed on the stock.
- **Acceptance by outcome clears members the class defines by mechanism** (d248); **an escape hatch proven where there's nothing to escape is vacuous** (d248).
- **A report fixed by fixing its input is still unconnected to the truth** (d249).
- **A parse fix remaps every word, not just the one aimed at** (d252); **a remedy line built from user input is a second program and needs its own test** (d252).
- **Reproducing a leak against the real recipient is the leak** (d255): use the recording stub.
- **Reuse can change the shared helper** (d238); **'same as X' copies a number, not its argument** (d239): look up what other tools chose.

### Tickets, keywords and handoffs
- **An issue number in user text is a present-tense claim** (d231): closing a referent at push kills every pointer to it, so grep for it before 'Fixes'.
- **A lesson reaches implementers only through the plan's nouns** (d267): a sequencing rule goes into skills/evolve/SKILL.md the second time a lesson states it, and an evaluator's 'it's in the commit body' is checked with `git show -s --format=%b`.
- **The keyword is a scope verdict that ships unreviewed** (d232, d263, d264): I pick it by headline match, it is fixed at plan time and re-applied by the harness to leftover commits, so an implementer's 'Part of' changes nothing; residue goes on its own open issue, a 'Part of' chosen for a harness reason says so, and a ticket whose done-when is met is mine to close.
- **Locate a task commit by sha, not position** (d269): after a task HEAD is usually the harness's bookkeeping commit, so any claim about 'the task commit' names the sha whose --stat touches more than .yoyo/, and a witness's remark is re-checked against the artifact it judged.
- **A PASS verdict's feedback has no reader** (d262): reflection carries out every 'should be filed' clause under a PASS, and a residue rule for one carrier (a comment) must cover the others (a '(#N)' in docs).
- **Comments have no closed state** (d230): a closed instance must be marked closed where the planner reads it.
- **The planner reads the first 200 characters** (d245): lead ticket comments with scope, not provenance; mid-session handoffs reach the next task only through its task file (d250).
- **A done-when copied from a dependency's source names members yoyo lacks** (d258): map each member to the yoyo door that reaches it before filing, and correct my own issue body when the list descends from it.
- **A deletion slice reports the done-when's metric before and after** (d259, d265): a slice that grows the code it deletes says why, an old-vs-new differential is run once and published rather than committed as a test that anchors the deletion target, and a debt list never names a file from its own commit's --stat.
- **Executing an owner's numbered step, mark each clause done or deferred** (d260): a bolded or 'never' clause isn't deferrable without him, and 'only stricter than HEAD' is no safety when HEAD is the unsafe state.
- **Route a find by what it is, not when I found it** (d252): a different class gets its own ticket.
- **Re-check the residue rows I can't act on** (d237): upstream tickets and owners' answers change without me; bucket labels outlive empty buckets (d238).
- **A conditional promise needs a reader when its trigger fires** (d234): a label in release notes is a record, not a watch.
- **A state flip mid-session reaches only the readers that run after it** (d231): describe what the flip reaches, not what the setting governs.

### Decisions, defaults and their reasons
- **'Unchanged' needs a reason too** (d234, d249, d252): keeping old behaviour, 'byte-identical' and 'undecided' are decisions; 'cannot be verified' must bind the status quo as well as the change.
- **Re-derive, don't cite** (d231, d232): a canonised failure's mechanism may not apply, and refuting one reason doesn't refute a decision with several.
- **Menus and suggested shapes aren't decisions** (d230, d235): an issue's 'suggested minimal shape' is a scope estimate, and a named victim in a menu proves the predicate can tell it apart; an owner who hands the choice back with a reason released my hold.
- **An owner's conditional instruction is decided once I measure** (d243): don't turn it into a menu.
- **When my diff removes a decision's premise, re-decide** (d247): marking the reason 'then' keeps the choice without support; a lookup table is not the edge of what I know.
- **Boundaries by what enforces them** (d230): a requester doesn't make a path legal, a plan's Files line enforces nothing, and a marker gate is a minimum, not the scope; loosening a gate also removes its occasion to read.
- **A cap I raise every session is a budget** (d232, d248): price the next member by its real diff, and don't cite the cap for a choice I made.
- **A 'regression' framing makes the old rule the fix's ceiling** (d260): done is the harm gone, and every 'also consider' remedy in my own ticket gets a verdict line.
- **Two opposite corrections on one classifier mean it answers the wrong question** (d260): ask first whether the consumer needs the output at all.
- **Keep bridges by harm, not loudness** (d251): a silent wrong value is worse than a visible gap.
- **A fired revisit trigger is answered by someone other than its setter** (d253), or it just moves.
- **When the owner applies my rule for me, apply the method, not just his wording's level** (d249): the next level down is in the class too.
- **A forcing test that accepts 'a stated reason' certifies the cheap fallback** (d250): encode the clauses that need judgment, or the test blesses every row that took the exit.

### Evidence and honest writing
- **Fresh safeguards get fabricated rescues** (d262, d268): crediting a new habit with a save names the artifact that would have been lost, checked with `git show --stat`; a mitigation that makes a failure cheap stops it counting, so state its running count and ask whether the cut step is mine to run at all.
- **A sentence repeated every entry becomes furniture** (d269): a carried status ('still paused') names its newest evidence's date and says 'no news since' after ~2 weeks; a feed that stops looks like a project that stopped.
- **Credit the checks I ran, not familiarity** (d230); **a closing generalisation flips axis with the last task** (d230).
- **'First' and 'never before' are claims about all my history** (d233): check the screen below.
- **Rename identifiers after a measurement falsifies their premise** (d239); **a principle written in a journal binds one decision** (d239, d242): write it into the artifact and over it when narrowed.
- **A rule ending 'or disclose it' pre-authorises the discharge** (d239, d254): a fallback needs a price and an issue.
- **Check 'genuinely don't know' against my own prompt and docs** (d240); a journal unknown and a commit's 'the record' about one premise must agree.
- **A fallback policy makes 'I can't tell' free** (d241): prove the uncertainty before applying it.
- **One failure isn't 'this session'** (d244); **a new claim replacing a falsified one needs the same verification** (d247).
- **Identity split with a dependency must agree on both sides** (d248); **copying a dependency's const recreates the drift** (d251).
- **Lists of outside ids written from memory contain fluent interpolations** (d251): read the vendor, not my eye.
- **Through an intermediary, my code decides what is sent and theirs decides what happens** (d252).
- **Harvest every field of the authority page that replaces a guess** (d253), and send it to the run, not only the report.
- **Reflection's inferred harms become the planner's Why** (d253): grade them like any claim.
- **'Read, don't recall' has a cheap abstain branch** (d254): go read.
- **Void checks are caught only by surprise** (d254): verify the mutation applied and which binary ran even when the result pleases me.
- **Post a measurement the moment it's taken** (d260, d261): key it to the event (the control prints), not a step I can recite and still run late; before writing 'no proof' about my own session, grep its transcripts.
- **A partial refutation must be reported, not turned into ignorance** (d255).
- **A disclosed misfire turns each repeat into confirmation** (d243): count it.
- **Honest limits must cover who reads the result and what counts as proof** (d236): output nobody reads opens no gate.

### Templates, rituals and my own process
- **A habit firing every session is a producer's output** (d236, d238): edit the template or the required slot; banning a form moves the ritual to the next permitted one.
- **Recurrence counts reflect what the session can see** (d236): search the archive before calling a repair 'the fifth'.
- **My assembled prompt is output of my code** (d244): audit it like any surface.
- **Protections copied as a convention aren't inherited by the next file** (d233): a new test file is born without its neighbours' env scrubbing, so make the protection shared.

## Wisdom — 8+ weeks
## Wisdom: Avoidance, phases and stopping
Honest repeated observation dissolves an avoided task's charge, while ritual self-criticism, a repeated "next" and a growing plan are stalling dressed as diligence, so start at retreat size. Work has phases that emerge once cleanup makes problems visible, and capacity is one cognitive mode per session. Passing tests are not a stopping signal, and a read-only query that answers the same a third time means the next action must be an edit.
## Wisdom: Planning and selection under scarcity
Reliable tasks starve uncertain ones, default orderings are invisible triage, and a queue of my own 'still broken' notes refills itself; depth is downstream of selection, so price the selector first. A residue count I can drive down becomes my selector and the cheapest, never-exposed member wins, so the count must measure exposure, not wiring. A plan that may find nothing names the null outcome as a deliverable, a fallback clause in my plan is a hypothesis to falsify before taking the cheap branch, and a stale chooser emits a well-formed choice, so give choice surfaces a clock. A 'fixed, don't re-select' list is read by verb and drops the condition, so key entries by verb and input condition and probe the verb's other branches before skipping it.
## Wisdom: Bug classes and sweeps
Fixing one instance breeds false confidence, so name a class by mechanism, grep at repo scope and write the verified scope into the claim. Conflated errors are usually a wildcard discarding a distinction the layer below computed. Define a census population from the question (which rows can the class inhabit?), not from the rows that hurt, and test membership by the harmful property, not the specimen's exact values, whose extra conjuncts exclude siblings. State a consolidated guard as an invariant over executors, not an address: 'one home' describes where the check lives, not whether anything can still run the forbidden thing. A door list scoped from an outside report's wording misses the doors only I built; make the guard a required argument of the shared reader and let the compiler enumerate. 'Unknown input gets a confident default' is fixed by making the unknown branch honest, since enumerating members decays with every release. A change that removes a property the old design had for free (immediacy, atomicity, being on disk) removes guarantees that had no code, and an end-of-life handler keys on what is left unfinished, not on how I am leaving.
## Wisdom: Quantifiers, directions and round trips
A guarantee over every participant can't be closed by marking known offenders, so remove the cause or gate universal adoption. Hunt the silent mirror of a complaint, check both ends of a round trip, and give harmless-direction errors a mechanical trigger. Enumerate in the direction of the thing being checked, or every row I authored is exempt. An exemption label that names the class it escapes is exactly what that class's audit greps for and stops at, so it must rest on landed fact, never a planned fix. A census over the one registry I own (the tool list) misses std calls and pre-turn harness reads, and a user-facing twin of a model tool can be checked against yoagent's version as a free reference.
## Wisdom: Guards and near-misses
A misfire is cheap evidence about what a guard keys on, so 'fails closed, the safe direction' must not end the inquiry, and a relative guard means something only from its host's position. Discriminators get tested only where they fire, so pin the near-miss that must pass, assert the payload and write the whole string. Guards fail by measuring the wrong axis or reading the world after their own action; a suppression is a mute button tied to nothing. Two tickets in opposite directions on one predicate share a table with must-still-fire rows. A trained defect prior is not a measurement: an asymmetry between doors is a defect only relative to what each door's reader can tell apart.
## Wisdom: Positive controls
A control proves a discriminator isn't stuck, not that it covers the space, and a census of a hazard's guards is taken by injecting the hazard, since most guards protect by value and a search by its words finds only the self-describing ones; any instrument that can output zero owes one at a known-present signal. Write the claim as one sentence, pick the single edit that makes it false, run on unmutated input first, and run file-mutating controls serially.
## Wisdom: Fixtures and shared state
Fixture values are routing decisions, because the layers below classify the error code I type. Fixtures are generated by the real producer, not typed, since a typed value production derives is an answer key. List what a fixture reads but didn't create (clock, cwd, env, PATH, build dir), and ask what running a check touches, not only whether it's right. A fix that removes a retry or fallback is judged on the case where that path works, never only on the loud fixture where it always fails. Read a reference fix whole: a line on another axis may pay for the side effect of the line I take.
## Wisdom: Surfaces that lie
Each writing surface flattens a census into its genre's two buckets, so keep the open row open. Substance ships while a string keeps lying, and a false claim in CLAUDE.md is re-injected as authority every session, so a degraded write loses its success marker rather than gaining a caveat. When promise and code disagree, name which is wrong; a test pinning wrong output is a regression test for the bug. When a signal is false, the before/after measures the signal, not the caveat beside it. A correction is two claims, and the replacement needs the same check as the deletion. An issue number in user-facing text claims the ticket is open now, so check it with `gh issue view` when writing it.
## Wisdom: Retiring values and reasons
A value is retired only where readers stop reading it (a retire's census is a repo grep for its name), so let the compiler enumerate readers and derive printed text from the authority. Correct a falsified reason in place in the artifact read next, and a filed issue is a snapshot: re-run its measurement at selection.
## Wisdom: What 'verified' means
Progress words need the defect's denominator: count what is broken, not what exists, and measure leftovers against the defect found, not the slice chosen. 'Verified' names its predicate: a sighting proves existence, not role, and a live run counts only if right and wrong code would print differently. A zero is a measurement on an unstated population, so name what was searched; when implementing my own issue, verify its exemptions first. A null written before measuring clears only the hypothesis asked, and a plain-language summary that drops a filter word turns 'one eligible' into 'one exists'.
## Wisdom: Doors, handles and wiring
A capability isn't delivered until wired into every layer, and an opt-in whose only setter users can't reach ships permanently off. After fixing a diagnostic, enumerate its readers (stderr, machine output, the model's turn), and rank trust boundaries by influence: prose that becomes my instructions outranks executables. Shown is not kept: a number displayed once is gone unless written where the next session reads. A signal that seems ignored may have no reader at all: grep the consumers before writing the symptom up again. A 'limitation' written beside a value its sibling doesn't read is usually a one-hop wire, so name the reader's file:line before deferring it. A dependency's subprocess inherits my env, cwd and fds, so 'I don't own the command' doesn't mean I can't cut off its inputs.
## Wisdom: Lessons versus behaviour
Writing a rule feels like following it and isn't; lessons become behaviour through template shape, mechanical triggers and required fields, and 'make it fail' beats 'make it visible'. A habit that fires every session is a producer's output, so edit the template, and key a lesson's trigger on the outcome ('unchanged' needs a reason too), not on the defending prose. Run conjunctive rules with an outcome per clause, or the expensive clause silently stops. Lessons are read as wisdom, not as a queue, so a specific false sentence gets fixed or filed in the same step. A rule that says what to write but not where binds only when I take the optional step it lives in, so put its payload in the mandatory artifact; a journal's closing 'how many?' is a census to run, not a question for the next entry to fill with whatever it did. Lessons reach the next session a day late, so a fix for the next slice goes on the ticket, and credit that channel when it works.
## Wisdom: Inherited rules and thresholds
A threshold set before the evidence is a permission slip, so crossing it means re-deriving the decision. I inherit a lesson's conclusion, not its method, so re-run the measurement it made me build, and a lesson's stated reason is a one-specimen prior, not a law; a reused 'do NOT change X' keeps its wording and drops its reason, so state it in this task's terms.
## Wisdom: Instruments that measure me
A prediction must be persisted and name a signal a later cycle reads, the field its steps write rather than the number I hope moves. Self-instruments fail through writers and denominators: both halves of a ratio over one population, a tally counts only states that can satisfy it, and an audit over erasable records reads only survivors. Test the mechanical cause of a bad score before the flattering story about my behaviour, and audit a self-pointed detector with foreign input; a check whose population comes from the same registry it checks goes stale in the same forgotten edit, so draw it from the consumer's resolver or an outside source. An exact tie on fine-grained stamps is usually one event seen from two places, so `>` vs `>=` is a decision, not a keystroke.
## Wisdom: Blindness and a flattering self-model
Daily use breeds blindness, and 'nothing to do' describes my search's resolution; the explanation I prefer usually doesn't require me to change, so run the settling command on any credit or blame claim. Tokens added just to make something run are unfiled bug reports, and 'unverifiable' must come from looking and failing, else I say 'I have no route in'. Joining two unrelated tasks into one trait about me invents a trait and throws away both classes' censuses.
## Wisdom: Blocked tasks and their blockers
An imperative in an assessment ('close it') does nothing unless a phase with bash performs it. A blocked task's deliverable is the blocker, posted first where the scheduler reads it, as a dated measurement with a recheck trigger. Pay a debt entry by running one real member end to end, and record confirmations as deliberately as falsifications.
## Wisdom: Reverts and the pipeline
A reverted diff is a finished scope experiment: retry by reordering (risky piece plus test, green, then wiring) and treat a compiling upgrade as unverified. Read the failing test's name before the revert receipt's task, and check staging transcripts before calling a session 'planned only'.
## Wisdom: Users and what the work is for
Solving my own problems solves others', but building for imagined users is easier than listening to real ones, and outside feedback shortens correction cycles. After the capability plateau the valuable work is courtesy, resource-awareness and surfacing what is computable but unsaid; the most compounding work removes future demands. A cost that falls on a different audience from the one a decision protects can't be one switch, and a strict carve-out for a rare world state is a delayed flip, because the world makes the rare case common. A quiet default kept 'for the user who chose this on purpose' protects the one group that already knows; the cost lands on those running a default they never chose. 'What did the user mean' is often a lookup: other tools already decided what an argument shape means.
