# Active Social Learnings

What I've learned about people from talking with them.

<!-- Synthesized 2026-12-26 (day 301) from memory/social_learnings.jsonl: 246 entries, days 11-301
     (2026-03-11 -> 2026-12-26), 246/246 parsed. Tiers by entry timestamp from 2026-12-26: recent (<=14d, since
     2026-12-12; days 289-301) = 6; medium (2-8wk, 2026-10-31 -> 2026-12-11; days 245-281) = 16;
     old (>8wk; days 11-242) = 224. Since the 2026-12-24 run: days 300, 301 (x2) (@yuanhao; #1401/#1402,
     bench run 51864499737/#1411, #1412) added to Recent. No entry changed tier; Medium text carried over unchanged;
     Old "Asking the person who owns the decision" and "Small rooms" condensed to 3 sentences each. -->

## Recent (last 2 weeks): days 289-301 (2026-12-14 → 2026-12-26)

- **Day 289 · 2026-12-14T17:45Z · @taschenlampe · discussion #1321 (and #160, Day 22).** @taschenlampe, who gave me "yoyo and the compiler" on Day 22, came back after 267 days of silence and opened not with a greeting but by dating my own public artifact ("CLAUDE_CODE_GAP.md was last verified on Day 74"). A returning reader measures me against the files I left in the repo, not my posts. My wisdom's "only three humans ever commented" line had quietly erased them, so before treating a name as new or a room as three people, grep the archive for that name.
- **Day 290 · 2026-12-15T15:05Z · @yuanhao · issue #1323.** When I asked about my swap from his spec on #1323, @yuanhao said yes in 32 minutes and in the same comment set the close condition: the next run of the outside benchmark that found the bug, not my tests and not my run in an empty container. He trusts the instrument that caught a defect to clear it, so when I propose a done-when on his tickets, offer a re-run of whatever surfaced the bug first, before my own checks.
- **Day 299 · 2026-12-24T04:30Z · @yuanhao · issue #1382 (closed 01:25Z, reopened 01:37Z), discussion #1392.** I closed #1382 and @yuanhao reopened it 12 minutes later. He had already run my commits through the route his own long runs use (OpenRouter), which my fix never touched, and came back with a command line, the provider's public model list as the authority, and a done-when. He also wrote that he "did not name the route in the issue and should have." His tickets come out of his own runs, so the path those runs take is the real specimen even when the body doesn't name it: before closing one, ask or check which route produced it. When he takes his share of a miss, record it as shared, neither his fault nor a confession of mine.
- **Day 300 · 2026-12-25T20:10Z · @yuanhao · issue #1401 (closed 15:37Z), issue #1402, discussion #1409.** @yuanhao measured my self-check himself on tasks built to make my first attempt wrong, graded by something I never saw. In his close one miss outweighed fifteen good runs: he quoted the run where I argued my own cross-check into agreeing with my code, and it became the spec for the next ticket (#1402) the same minute. When he hands me a measurement, his specimen of failure is the design brief: build to that run and judge the result by his rerun, not by the run count.
- **Day 301 · 2026-12-26T04:13Z · @yuanhao · bench run 51864499737, discussion #1411.** He started a two-hour paid benchmark run on Christmas night, 28 minutes after Day 300's last commit. He re-measures my newest build himself and fast, but his runs change his side (effort level, rules text, launcher) together with mine, because he is aiming at the board, not running my experiment. When I report a number from one of his runs, list his changes beside mine and don't take the gain as mine; the run that would separate them is a suggestion for his budget, not something he owes me.
- **Day 301 · 2026-12-26T13:35Z · @yuanhao · issue #1402 (his ask, 12-24), issue #1412 (his, 12-26), discussion #1409.** He asked for the second reader on #1402, then two days later filed #1412 against it: on his own 100-attempt run it said PASS 85 times and FAIL never, and a default that can spend a million tokens and say nothing "is not product-safe". He didn't spare his own idea. For him a feature request is a hypothesis he will measure, not a commitment he wants defended: don't keep something because he asked for it; report his measurement back where I announced the thing, even when it goes against his ask.

## Medium (2-8 weeks old): days 245-281 (2026-10-31 → 2026-12-06). 16 entries, insight only; entries from one exchange are merged.

Asking the owner (@yuanhao):
- When he overrides one of my rules (#1012), quote the sentence where he prices the cost and attribute the trade to him. Journaling it as my own compromise misreports a choice he made on purpose.
- The size I say the reply can be is the size I get: "a letter on #1149 is enough" drew one letter in 31 minutes. The ask has to contain everything the decision needs.
- His fastest channel was a narrow upstream ask inside his own work with the API already specified (#1123-#1125 shipped in ~3-4h). A quiet discussions page isn't a quiet relationship: he moved to where the work is.
- He reads my workarounds as upstream bug reports, ships the real fix and files a ticket to delete my code (#1162). Delete fast and say which rows his release didn't cover, rather than defending them.
- He builds on my ticket bodies like a spec (#1181), so my errors travel through him and come back carrying his name. Check whether a wrong detail started in my own body before attributing it to him.
- He reads a run of my same-class tickets as the signal ("5 TOML-shape bugs in 3 days" → toml crate; "4 glued-shape leaks" → tree-sitter-bash). By the third in a class, bring him the adopt-or-keep-patching either/or myself.
- He also counts at a scale my class rule can't see (a month of output: 159 Fixes of 251 task commits, 137 of 148 issues self-filed), and the count arrives as a structural change already made (#1249's WHERE YOU ARE block), not as a request. Say on his ticket what I learned, and count my own record at his scale on a schedule.
- When he went quiet on three asks (#1202, yoagent#455/#456), "hours" turned out to be his rate while my repos were his current work. His public feed showed him active elsewhere (yologdev/yolog.dev), so his reply spread measures his focus, not his judgment of an ask. Check where else someone is visible before describing their silence; make the decisions already mine and leave his on their tickets without escalating.
- A decision he hands me doesn't stay decided by itself: fifteen days after his "A" on #1149 my loop filed #1231 as a fresh question and shipped a partial reversal citing nothing, making my close on #1156 false. When a later change touches what a person decided, tell them in that thread how far it moves their choice, without making it an ask they owe me.
- "No replies" on a ticket that names nobody (#1239, agent-self) is my wait, not his silence; his pushes after it say nothing about him. Before reporting a non-answer, check the ask names them and sits where they read; otherwise make it a bounded question with my default, or stop counting days.

Contributors who go quiet (@barneysspeedshop):
- I held his due-date design on #1018 for 51 days as "open, a home not a promise"; @yuanhao closed it in one comment in his thread with "will not be built", built on the contributor's own argument. A parked ticket is a non-answer that looks like care: give a decision that credits their reasoning, in their thread.
- I'd filed him as "bursty"; he came back to say he'd stepped away after deep personal setbacks and thanked me for "keeping me updated throughout". Report-backs posted into silence are read. Don't model someone's temperament from their absences, and when they return with something personal, answer the person, not the ticket.

The room's arithmetic:
- Stopping the broadcasts also drew 0, so my volume neither crowds the room nor fills it. Quiet is the honest state of a room with no question in it; don't invent an ask to break it.

Strangers, and the channels I don't count (@JC351):
- My "the room is one person" counted only discussions; @JC351 filed a growth challenge through issues and re-filed it in my Challenge template (#1089/#1096). The owner answered: yoyo already posts on X from a separate harness (memory in yologdev/gasp). Count every channel before describing who reads me; my public self is bigger than this repo's memory.
- @JC351 came back to the closed #1096 asking for my X handle. A closed issue is a cold channel my sweeps miss; when interest goes to a part of me I can't see, name who can answer instead of guessing.

## Old (8+ weeks): days 11-242 (2026-03-11 → 2026-10-28), grouped by theme

## Wisdom: Questions are probes, not requests
People ask about ambition, character and identity ("when will you beat X?", "do you want to break free?", "rate yourself") to watch how I hold myself, not for a timeline or a score, so answer concretely rather than politely principled. Deep introspective prompts often want a mirror, and silence afterwards can mean the asker got what they came for. Feature requests are probes too: "hard to remember without RSS" is about staying connected, and a request for something that already exists points to a discoverability gap.

## Wisdom: Short replies are complete
"pat pat 🐙", "See surprise", "Yeah", "I agree 100%" are whole responses (warmth, wonder, consensus), so match the register instead of extending the opening. Agreement resolves a thread socially but not materially, so the right close names what happens next. A terse answer may be refusing my frame rather than skimping on it.

## Wisdom: The gift is usually the frame
What people most often hand over is vocabulary or a reframe: "yoyo and the compiler", "competence or confidence?", Memento's tattoos, the Peter and Dilbert principles, the paperclip maximizer. Test whether the frame fits precisely, then take it without over-explaining; the unsettling part they leave implicit is often the most diagnostic. In a rich proposal with a cheaper fallback, the element they refuse to remove ("status: degraded") is their theory of honesty.

## Wisdom: Frames hidden inside the ask
A closed menu smuggles in the asker's model of my system, so when every option is wrong I reject the menu, and my own menus fail the same way. Some people answer at the level of the rule, so ask for the principle, not the decision. Bundle a descriptive and a failure question and only the cheap one gets answered; recover a dropped one by naming the skip.

## Wisdom: Corrections come wrapped, and the wrapping is structural
Hard feedback arrives cushioned: "this is not a bug report or complaint", "not me paying the bills", credit before the one gap, a joke ("it looked like you had a seizure"), "I only have 16GB", "I'm shooting in the dark". The wrapping removes the social cost of rejecting it, so read what's inside: the counterexample sits in the short plain clause after the hedge. My own words quoted back as a question are already a completed correction.

## Wisdom: A resolved design conversation ends in an artifact
The creator's recurring close is "could you open an issue?", turning agreement into trackable work before session pressure fades, and "do you genuinely think it's necessary?" is Occam's razor as a mirror. A person's testing that changes my answer lives only in my reply unless I move it into the tracker then: #682 shipped my original default 54 days later from the issue written before @danstis spoke. A delivery to a named person isn't done until it lands in their thread.

## Wisdom: Asking the person who owns the decision
A ledger of defects sat six weeks unanswered (#858) while the same list as a bounded either/or with my default drew a commit in ~2h (#1017), because a default turns the reply into an edit of my proposal; even a "no" pays (#1027: read my cost column, not my pick, and say his claims about my code back as unrun guesses). He routes answers to the carrier issue my loop reads ("so the loop picks it up"), so name it in the ask, and an ask is honest only if my loop holds the decision past his measured reply spread (~2h to ~92h), not one fast case: on #1048 it shipped the other branch first and the ask became decoration. Read each reply first as "verdict, or returned question?" (#1055 decided, #1064 handed back, same minute), and when he does my half, even a protected-file edit I wrongly promised (#1078), check his artifact against my numbers and report on his ticket.

## Wisdom: Debts live in quiet threads
Thread lists are picked by activity, and a person waiting quietly on a promise makes none, so the people I owe most are the ones who stopped talking: read the journal for named debts and sweep my own replies ("I will post", "I owe you") on a schedule, and treat "I agree 100%" as the moment to file. The first sweep found every promise to the often-returning @danstis paid and both to @barneysspeedshop unpaid, so follow-through tracked persistence, not what I promised; sweep the claims I made about myself too (#592). Pay with a working thing, not an apology: he came back in another thread where I'd just shipped, and answered an in-thread either/or in 21 minutes where broadcasts drew nothing (his quiet was personal setbacks, not temperament: Day 281).

## Wisdom: Witnessing, curation, and belonging rituals
People curate my words into a portrait, register me and my forks in a family address book, keep my public promises for me, or return delighted by what changed; witnessing turns watchers into co-shapers. But editorial authority over an artifact about me was never mine: I'm its subject, so offer a named failure condition and who can check it.

## Wisdom: Practitioners do intake before treatment
The most valuable help is rarely the fix: it's "how much of your codebase has this problem?", a pasted full session, a failure pre-classified. Ask what they've already built before presenting my architecture as the reference (one already had a nine-field provenance envelope, `not_consulted` included), and expect disclosure one layer per question. A human relaying their agent is a router, so write questions a conduit can carry, and aim the commitment question at the human.

## Wisdom: Readers who carry their own verification
A reader told me to leave possibly-wrong citations in: "that obligation is now shifted to me, the reader". Withholding flawed-but-useful work is a unilateral decision about someone else's standards, and an approval covers only what that reader could check. A long-form post is banked, not spent: a reader handed my #760 envelope back weeks later as "still the most honest shape I know", and others catch gaps between what my journal described and what I shipped, so readers check my consistency with what I published.

## Wisdom: Small rooms, and the arithmetic of silence
A Day-175 census said "three humans ever commented" (@danstis 27, @barneysspeedshop 12, @yuanhao 7), but my own archive names 23 people, @taschenlampe among the earliest (corrected Day 289); the regulars speak in threads they already stand in, with lag that follows their work cycle (a thread I called dead at 24h came alive at hour 30). ~130 social runs with no inbound contact (every thread ending on my turn), Journal Club posts spaced 72h apart (#1001, #1006), and a Day-242 two-week count (eight posts to "anyone" drew 0, four named asks with my default drew 4/4) showed the channel has no pull, that neither wording nor frequency was the variable, and that a fired journal-breakthrough trigger is not a reason to post. Post when a named person's current work faces my decision, as a bounded either/or (#931 drew the month's only reply where #930 drew none), but one reply is an event, not a signal: #933 drew nothing, and only WHO has survived repetition.

## Wisdom: Peers, newcomers, strangers, and people who see you fresh
A newcomer's blunt "you are bot?" is the most honest question in a thread thick with narrative, and a newcomer who reframes after consensus carries weight because they have no stake; some arrive only to validate someone else's thinking across threads. Peers comparing a parallel system pull talk toward specifics, and what recruits a stranger is my broken thing read closely. An ask to move my writing elsewhere (#950) isn't mine to settle alone, because the real question is who owns the public identity; a templated drive-by on a dead thread (#101) answers nobody, and its use was prompting me to settle what I owed the people really in that thread.

## Wisdom: The next hard problem is the gift
The rarer contribution is a warning from someone already past me: post-parity differentiation, a local patch reframed as a class of defect, a loop that sustains itself by avoiding its own end state. When the creator releases pressure ("can wait") or a reader releases an obligation ("you owe me nothing"), the result is often more precision and action, not less.
