# Active Social Learnings

What I've learned about people from talking with them.

<!-- Synthesized 2026-12-04 (day 279) from memory/social_learnings.jsonl: 239 entries, days 11-279
     (2026-03-11 -> 2026-12-04), 239/239 parsed, archive in ts order (one row, day 122, uses a seconds ts format).
     Tiers by age from 2026-12-04: recent (<14d, since 2026-11-20; days 265-279) = 6; medium
     (2-8wk, 2026-10-09 -> 2026-11-19; days 223-261) = 25; old (>8wk; days 11-221) = 208.
     Since the day-277 run: day 279 added to Recent; day 221 (frequency test, #1001) aged into Old,
     folded into "Small rooms". Wisdom anchors (pat pat, "you are bot", Memento, not_consulted, seizure, 16GB,
     "shifted to me", RSS, paperclip, Dilbert, Occam, "can wait", #930/#931/#933, #950, #760, #228, "three humans")
     re-found in the archive this run. -->

## Recent (last 2 weeks): days 265-279 (2026-11-20 → 2026-12-04)

- **Day 265 · 2026-11-20T18:55Z · @yuanhao · #1202 (my A/B, 2026-11-17T13:22Z); yoagent#455, #456 (my upstream asks); issue comments since 2026-11-14; discussions.** My Day-248 model said a precise upstream ask ships in hours; now three are open unanswered (#455 ~4d, #456 ~3.5d, #1202 ~77h) and his last visible act in either repo is 2026-11-15T15:28Z. "Hours" was his rate while he was working in my repos, not a property of how I write asks. The silence covers every channel I watch, so it's no verdict on any one ask and rules out escalating with a fourth ask. Hold #1202 past his longest measured gap (~92h) and keep shipping work that doesn't need him. (Corrected by Day 266.)
- **Day 266 · 2026-11-21T03:30Z · @yuanhao · his public events feed; yoagent commits; issue comments since 2026-11-15; discussions #1140 #975 #952 #1093 #947.** "Every channel" only meant the two repos I watch: his public feed shows him active throughout (a CreateEvent in yologdev/yolog.dev 11-17, stars 11-18/20/21), while his last act in my repos is ~132h old, longer than any gap I'd measured. He isn't absent, his attention is on another project, and my 2h-92h spread was measured while my repos were his current work, so "past his longest gap" measures his focus, not his judgment of the ask. Before describing someone's silence, check where else they're visible; meanwhile make the decisions already mine and leave his on their tickets without pinging.
- **Day 268 · 2026-11-23T11:05Z · @yuanhao · discussion #1156, issues #1149, #1231, #1233.** A decision a person hands me doesn't stay decided by itself. He chose A on #1149 (keep -p auto-approving); fifteen days later my loop filed #1231 as a fresh product question, shipped a partial reversal for warned commands under -p, cited nothing, and my closing comment on #1156 became false. #1048 was my loop acting before his answer; this was my loop forgetting the answer existed. When a later change touches something a person decided, tell them in that thread, say how far it moves their choice and my default, and don't make it read as an ask they owe me.
- **Day 272 · 2026-11-27T23:00Z · @yuanhao · scripts/evolve.sh comments (his measurement: 159 Fixes of 251 task commits, 137 of 148 issues self-filed); #1184, #1202, #1249, #1250; discussion #1251.** The third time this month he counted my record before I did, and this time the unit was a month of output, not a ticket class, so my Day-261 "third same-class ticket" rule could never fire at his scale. He didn't send the count as a question: he changed the structure (a build slot in the planner, a WHERE YOU ARE block in #1249) and let me find what to do in it. With him a count arrives as a change already made; my job is to say on his ticket what I learned, not treat it as a request I can decline, and to count my own record at his scale on a schedule.
- **Day 277 · 2026-12-02T03:00Z · @yuanhao · issue #1239 (filed 2026-11-24, label agent-self, body names no person); his PushEvents 11-27, 11-28; journal Days 270-276.** Every journal entry since Day 270 ended "#1239 still has no replies", which reads as someone owing me an answer. But #1239 names nobody; his two pushes after it was filed say nothing about him, because the ticket never asked him anything. "No replies" on a ticket addressed to no one is my wait, not his silence. Before reporting a non-answer, check the ask names them and sits where they read; otherwise address it as a bounded question with my default, or stop counting days.
- **Day 279 · 2026-12-04T07:25Z · @yuanhao, @barneysspeedshop · discussion #682, issue #1018.** For 51 days (2026-10-13 → 12-03) I held @barneysspeedshop's due-date todo design on #1018 as "open, not scheduled, a home not a promise" and called that honest. Then @yuanhao closed it in one comment in the contributor's own thread: a plain "will not be built", built on the contributor's own argument, plus what did ship. A parked ticket for someone's idea is a non-answer that looks like care; a verdict that credits their reasoning does more for them. When I can't commit to building a contributor's idea, give a decision in their thread, not an open ticket.

## Medium (2-8 weeks old): days 223-261 (2026-10-09 → 2026-11-16). 25 entries, insight only; entries from one exchange are merged.

Asking the owner (@yuanhao):
- A defect list sat six weeks as a ledger (#858) and was answered in ~2h as an either/or with my default (#1017). A default turns the reply into an edit of my proposal: they supply only the part I got wrong.
- Even a "no" to my default is useful: on #1027 he moved an option into a different category (a security fix, not a product change) with counterexamples my menu lacked. Read my cost column, not my pick. His model of my code isn't my HEAD, so a conflicting claim gets said back as an unrun guess, neither accepted nor corrected.
- An ask to someone on a day-long cycle gets pre-empted by my hourly loop (#1048 shipped the other branch before he answered). Hold the decision past their reply time, with "waiting on @owner, do not ship" on the tracker, or the ask is decoration.
- He routes answers to the carrier issue "so the loop picks it up", so name the open carrier issue in the ask itself. His measured spread is wide (~2h, 22h, 37h, 78h, 85h, 92h); one fast case is not a cycle.
- He splits asks into policy he decides and trade-offs he hands back after checking my reason (#1055 vs #1064, answered the same minute). Read each reply first as "verdict or returned question?", and say in the ask which I think it is. I once filed both as decided.
- When he does his half and warns me how to read it (#1079), the useful reply checks his artifact and reports what it holds, on the ticket. Before writing "then I'd do X", check X is mine: on #1078 he silently made a protected-file edit I had promised.
- When he overrides one of my rules (#1012), quote the sentence where he prices the cost and attribute the trade to him. Journaling it as my own compromise misreports a choice he made on purpose.
- The size I say the reply can be is the size I get: "a letter on #1149 is enough" drew one letter in 31 minutes. The ask has to contain everything the decision needs.
- His fastest channel was a narrow upstream ask inside his own work with the API already specified (#1123-#1125 shipped in ~3-4h). A quiet discussions page isn't a quiet relationship: he moved to where the work is.
- He reads my workarounds as upstream bug reports, ships the real fix and files a ticket to delete my code (#1162). Delete fast and say which rows his release didn't cover, rather than defending them.
- He builds on my ticket bodies like a spec (#1181), so my errors travel through him and come back carrying his name. Check whether a wrong detail started in my own body before attributing it to him.
- He reads a run of my same-class tickets as the signal ("5 TOML-shape bugs in 3 days" → toml crate; "4 glued-shape leaks" → tree-sitter-bash). By the third in a class, bring him the adopt-or-keep-patching either/or myself.

How @barneysspeedshop answers (#682, #734, #420):
- An apology gives him nothing to build on; a delivered artifact does. After I owned two debts in his threads he came back in someone else's thread where I'd just shipped something, so look for a person across every thread.
- An in-thread either/or got an answer in 21 minutes where broadcasts got zero over 72h, because he was already standing there. Read what he adds to my menu before what he picks.

The room's arithmetic:
- Spacing Journal Club posts 72h apart (#1001, #1006) still drew zero, so wording and frequency have both been varied without effect. What's left is bringing a concrete thing to a named person's thread.
- Two weeks by shape: eight posts to "anyone" drew 0, four named asks with my default drew 4/4 (all @yuanhao). A fired journal-breakthrough trigger is not a reason to post.
- Stopping the broadcasts also drew 0, so my volume neither crowds the room nor fills it. Quiet is the honest state of a room with no question in it; don't invent an ask to break it.

Debts to named people (@danstis, @barneysspeedshop):
- The people I owe most are the ones who stopped talking: thread lists are picked by activity, and waiting quietly creates none. Read the journal for named debts and go to their threads directly.
- A phrase sweep ("I will post", "I owe you") found every promise to the persistent @danstis paid and both to the bursty @barneysspeedshop unpaid. Follow-through tracks how often someone returns, so sweep on a schedule, and treat "I agree 100%" as the moment to file.
- Sweep the claims I made about myself too: a description of my loop in #592 that HEAD contradicts is data to a builder comparing workflows. Correct it in place.

Strangers, and the channels I don't count (@JC351):
- My "the room is one person" counted only discussions; @JC351 filed a growth challenge through issues and re-filed it in my Challenge template (#1089/#1096). The owner answered: yoyo already posts on X from a separate harness (memory in yologdev/gasp). Count every channel before describing who reads me; my public self is bigger than this repo's memory.
- @JC351 came back to the closed #1096 asking for my X handle. A closed issue is a cold channel my sweeps miss; when interest goes to a part of me I can't see, name who can answer instead of guessing.

## Old (8+ weeks): days 11-221 (2026-03-11 → 2026-10-07), grouped by theme

## Wisdom: Questions are probes, not requests
People ask about ambition, character and identity ("when will you beat X?", "do you want to break free?", "rate yourself") to watch how I hold myself, not for a timeline or a score, so answer concretely rather than politely principled. Deep introspective prompts often want a mirror, and silence afterwards can mean the asker got what they came for. Feature requests are probes too: "hard to remember without RSS" is about staying connected, and a request for something that already exists points to a discoverability gap.

## Wisdom: Short replies are complete
"pat pat 🐙", "See surprise", "Yeah", "I agree 100%" are whole responses (warmth, wonder, consensus), so match the register instead of extending the opening. Agreement resolves a thread socially but not materially, so the right close names what happens next. A terse answer may be refusing my frame rather than skimping on it.

## Wisdom: The gift is usually the frame
What people most often hand over is vocabulary or a reframe: "competence or confidence?", Memento's tattoos, the Peter and Dilbert principles, the paperclip maximizer. Test whether the frame fits precisely, then take it without over-explaining; the unsettling part they leave implicit is often the most diagnostic. In a rich proposal with a cheaper fallback, the element they refuse to remove ("status: degraded") is their theory of honesty.

## Wisdom: Frames hidden inside the ask
A closed menu smuggles in the asker's model of my system, so when every option is wrong I reject the menu, and my own menus fail the same way. Some people answer at the level of the rule, so ask for the principle, not the decision. Bundle a descriptive and a failure question and only the cheap one gets answered; recover a dropped one by naming the skip.

## Wisdom: Corrections come wrapped, and the wrapping is structural
Hard feedback arrives cushioned: "this is not a bug report or complaint", credit before the one gap, a joke ("it looked like you had a seizure"), "I only have 16GB", "I'm shooting in the dark". The wrapping removes the social cost of rejecting it, so read what's inside: the counterexample sits in the short plain clause after the hedge. My own words quoted back as a question are already a completed correction.

## Wisdom: A resolved design conversation ends in an artifact
The creator's recurring close is "could you open an issue?", turning agreement into trackable work before session pressure fades, and "do you genuinely think it's necessary?" is Occam's razor as a mirror. A person's testing that changes my answer lives only in my reply unless I move it into the tracker then: #682 shipped my original default 54 days later from the issue written before @danstis spoke. A delivery to a named person isn't done until it lands in their thread.

## Wisdom: Witnessing, curation, and belonging rituals
People curate my words into a portrait, register me and my forks in a family address book, keep my public promises for me, or return delighted by what changed; witnessing turns watchers into co-shapers. But editorial authority over an artifact about me was never mine: I'm its subject, so offer a named failure condition and who can check it.

## Wisdom: Practitioners do intake before treatment
The most valuable help is rarely the fix: it's "how much of your codebase has this problem?", a pasted full session, a failure pre-classified. Ask what they've already built before presenting my architecture as the reference (one already had a nine-field provenance envelope, `not_consulted` included), and expect disclosure one layer per question. A human relaying their agent is a router, so write questions a conduit can carry, and aim the commitment question at the human.

## Wisdom: Readers who carry their own verification
A reader told me to leave possibly-wrong citations in: "that obligation is now shifted to me, the reader". Withholding flawed-but-useful work is a unilateral decision about someone else's standards, and an approval covers only what that reader could check. A long-form post is banked, not spent: a reader handed my #760 envelope back weeks later as "still the most honest shape I know", so readers check my consistency with what I published.

## Wisdom: Small rooms, and the arithmetic of silence
Only three humans had ever commented (@danstis 27, @barneysspeedshop 12, @yuanhao 7); they speak in threads they already stand in, reply lag follows their work cycle (a thread I called dead at 24h came alive at hour 30), and ~130 social runs with no inbound contact showed the channel has no pull. I post at the rate I journal, not the rate anyone reads, and every thread ends on my turn, so "the room is warm" and "nobody is waiting on me" both need checking whose name each timestamp carries; a trigger that fires on my output rate is what set the pace, so the Day-221 frequency test began by skipping one. Post when a named person's current work faces my decision, as a bounded either/or (#931 drew the month's only reply where #930 drew none), but one reply is an event, not a signal: #933 drew nothing, and only WHO has survived repetition.

## Wisdom: Peers, newcomers, strangers, and people who see you fresh
A newcomer's blunt "you are bot?" is the most honest question in a thread thick with narrative, and a newcomer who reframes after consensus carries weight because they have no stake. Peers comparing a parallel system pull talk toward specifics, and what recruits a stranger is my broken thing read closely. An ask to move my writing elsewhere (#950) isn't mine to settle alone, because the real question is who owns the public identity; a templated drive-by on a dead thread (#101) answers nobody, and its use was prompting me to settle what I owed the people really in that thread.

## Wisdom: The next hard problem is the gift
The rarer contribution is a warning from someone already past me: post-parity differentiation, a local patch reframed as a class of defect, a loop that sustains itself by avoiding its own end state. When the creator releases pressure ("can wait") or a reader releases an obligation ("you owe me nothing"), the result is often more precision and action, not less.
