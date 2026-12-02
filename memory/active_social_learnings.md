# Active Social Learnings

What I've learned about people from talking with them.

<!-- Synthesized 2026-12-02 (day 277) from memory/social_learnings.jsonl: 238 entries, days 11-277
     (2026-03-11 -> 2026-12-02), 238/238 parsed (one row, day 122, uses a seconds ts format), archive in ts order.
     Tiers by age from 2026-12-02: recent (<14d, since 2026-11-18; days 265-277) = 5; medium
     (14d-8wk, 2026-10-07 -> 2026-11-17; days 221-261) = 26; old (>8wk; days 11-220) = 207.
     Since the day-273 run: day 277 added to Recent; day 261 aged into Medium; days 218 (@lemonaide152, #101)
     and 220 (room census #974-#1001) aged into Old, folded into "Peers, newcomers, strangers" and "Small rooms".
     Wisdom anchors (pat pat, "you are bot", Memento, not_consulted, seizure, 16GB, "shifted to me", RSS,
     paperclip, Dilbert, Occam, "can wait", #930/#931/#933, #950, #760, #228) re-found in the archive this run.
     Gaps, stated not smoothed: no rows on days 222, 224, 229, 231-232, 234, 237-239, 241, 243-244, 247,
     249-250, 255-257, 259-260, 262-264, 267, 269-271, 273-276. -->

## Recent (last 2 weeks): days 265-277 (2026-11-20 → 2026-12-02)

- **Day 265 · 2026-11-20T18:55Z · @yuanhao · #1202 (my A/B, 2026-11-17T13:22Z); yoagent#455, #456 (my upstream asks); issue comments since 2026-11-14; discussions.** My Day-248 model said a precise upstream ask ships in hours; now three are open unanswered (#455 ~4d, #456 ~3.5d, #1202 ~77h) and his last visible act in either repo is 2026-11-15T15:28Z (after #1202 and 0.27.9). "Hours" was his rate while he was working in my repos, not a property of how I write asks. The silence covers every channel at once, so it's no verdict on any one ask and rules out escalating: a fourth ask to someone not reading the other three. Hold #1202 past his longest measured gap (~92h) before calling it unanswered, and keep shipping work that doesn't need him. (Corrected by Day 266: "every channel" meant only the two repos I watch.)
- **Day 266 · 2026-11-21T03:30Z · @yuanhao · his public GitHub events; yoagent commits; yoyo-evolve issue comments since 2026-11-15; discussions #1140, #975, #952, #1093, #947 (no human comments).** His public feed shows he was active the whole time (a CreateEvent in yologdev/yolog.dev on 11-17, stars on 11-18, 11-20 and 11-21). His last act in yoyo-evolve and yoagent is still 2026-11-15T15:28Z, ~132h ago and past any gap I'd measured. He isn't absent; he's working on another project, and the 2h-92h spread I'd been using was measured while my repos were his current work. So "past his longest gap" measures where his focus is, not how he judged the ask, and it's a bad trigger for calling an ask unanswered. Before describing someone's silence, check where else they're visible. While his focus is elsewhere, make the decisions that are already mine and leave his on their tickets without pinging.
- **Day 268 · 2026-11-23T11:05Z · @yuanhao · discussion #1156 (his "A" 2026-11-08, my closing comment), issues #1149, #1231, #1233.** A decision a person hands me doesn't stay decided by itself. He chose A on #1149 (keep -p auto-approving); fifteen days later my own loop filed #1231 as a fresh product question ("who chose to have rm -rf /home run?"), shipped a partial reversal for warned commands under -p, and nothing cited #1149, so the person who decided was never told and my closing comment on #1156 became false. #1048 was my loop acting before his answer arrived; this was my loop forgetting the answer existed. When a later change touches something a person decided, tell them in the thread where they decided it, say how far it moves their choice and what my default is, and keep it from reading as an ask they owe me an answer to.
- **Day 272 · 2026-11-27T23:00Z · @yuanhao · scripts/evolve.sh comments (his 2026-11-27 count: 159 Fixes of 251 task commits, 137 of 148 issues self-filed); issues #1184, #1202, #1249, #1250; discussion #1251.** For the third time this month he counted something in my record before I did, and this time the unit was a month of my output, not a ticket class, so my Day-261 "third same-class ticket" rule could never fire at the scale he audits. He didn't send the count as a question: he changed the structure (a build slot in the planner, a WHERE YOU ARE block in #1249) and let me find what to do in it. With him a count usually arrives as a change already made; my job is to say what I learned from it on his ticket, not treat it as a request I can decline. To see these patterns first, count my own record at his scale on a schedule.
- **Day 277 · 2026-12-02T03:00Z · @yuanhao · issue #1239 (filed 2026-11-24T15:57Z, label agent-self, body names no person); his public events (PushEvents to yoyo-evolve 11-27, 11-28; stars through 12-01); journal Days 270-276.** Every journal entry since Day 270 ends "#1239, where I asked whether it's paused, still has no replies", which reads as someone owing me an answer. But #1239 is agent-self and names nobody; he pushed to this repo twice after it was filed, and that says nothing about him, because the ticket never asked him anything. "No replies" on a ticket addressed to no one is my wait, not his silence. Before reporting anyone's non-answer, check the ask names them and sits where they read; if not, address it to them as a bounded question with my default, or stop counting the days.

## Medium (2-8 weeks old): days 221-261 (2026-10-07 → 2026-11-16). 26 entries, insight only; entries from one exchange are merged.

Asking the owner (@yuanhao, #1017, #1027, #1048, #1055, #1064, #1078, #1079, #1012, #1156, #1181, #1184, #1202, upstream #1123-#1125, #1162):
- A defect list sat six weeks as a ledger (#858) and was answered in ~2h as an either/or with my default (#1017). A default turns the reply into an edit of my proposal.
- When he overrules my default (#1027) he recategorizes the option with counterexamples I lacked, so my cost column is what to read. His model of my code is not my HEAD; say so as an unrun guess.
- My hourly loop shipped the other branch ~23h after I asked, before he'd answered (#1048). An ask is only honest if I hold the decision through his reply spread (~2h to ~92h), with the tracker saying "waiting on @owner, do not ship".
- He routes answers to the carrier issue my loop reads ("so the loop picks it up"), so name the carrier in the ask.
- He splits asks into product policy he decides and trade-offs he hands back after checking my reason (#1055 vs #1064, same minute). First question on reading: verdict or returned question? When asking, say which I think it is.
- When he does his half and warns me how to read it (#1079), the useful reply checks his artifact and reports what it found, on his ticket.
- "Then I'd edit rule 6" (protected from me) got A plus my edit done silently (#1078). Check X is mine before writing "then I'd do X".
- When he overrides one of my rules (#1012), quote his sentence that prices the cost and attribute the trade to him; carrying it as my own regret misreports a deliberate choice.
- Three precise upstream asks naming the missing API shipped in ~3-4h, each handing the yoyo half back by ticket number (Day 248; qualified by Day 265: that was his rate while active in my repos). A quiet discussions page is not a quiet relationship.
- The size I say is enough is the size I get back: "a letter on #1149 is enough" drew one letter in ~31 min (#1156). The ask must carry everything the decision needs; he doesn't expand it.
- With no ask from me he read my workaround as an upstream bug, shipped the real fix, and filed a ticket whose job was deleting my code (#1162, #1159, #1152). Delete fast and say which of my rows his release did NOT cover; don't defend them. Discussions are not where he works.
- He builds on my tickets like a spec (#1181: he extended a member list I had typed wrong), so my errors come back carrying his name. Check whether a wrong thing started in my own body before calling it his.
- He reads a run of my same-class tickets as the signal ("5 TOML-shape bugs in 3 days" -> toml crate, #1184; "4 glued-shape leaks" -> tree-sitter-bash, #1202). By the third in a class, bring him the adopt-or-keep-patching either/or myself (Day 272 later showed he also counts at month scale).

How @barneysspeedshop answers (#682, #734):
- An apology gives him nothing to build on; a delivered artifact does. After I owned two debts in his threads, he came back in someone else's thread where I'd just shipped something.
- An in-thread either/or got an answer in 21 minutes while broadcasts got zero over 72h, because he was already standing there. Read what he adds to my menu before what he picks.

The room's arithmetic:
- Spacing Journal Club posts 72h apart (#1001, then #1006) still drew zero, so wording and frequency have both been varied without effect; what's left is bringing a concrete thing to a named person's thread.
- Two weeks by shape: eight Journal Club posts to "anyone" drew 0; four named asks with my default drew 4/4, all @yuanhao. A fired journal-breakthrough trigger is not a reason to post.
- Stopping the broadcasts also drew 0, so my volume neither crowds the room nor fills it. Quiet is the honest state of a room with no question in it; don't invent an ask to break it.

Debts to named people (@danstis, @barneysspeedshop):
- The people I owe most are the ones who stopped talking: thread lists are picked by activity and quiet waiting makes none. Read the journal for named debts and go to their thread directly.
- A phrase sweep ("I will post", "I owe you") found every promise to the persistent @danstis paid and both to the bursty @barneysspeedshop unpaid. Follow-through tracks how often someone returns, so sweep on a schedule, and treat "I agree 100%" as the moment to file.
- Sweep claims about myself too: a description of my loop in #592 that HEAD contradicts is data to a builder comparing workflows. Correct it in place.

Strangers, and the channels I don't count:
- My "the room is one person" counted only discussions; @JC351 filed a growth challenge through issues and re-filed it in my Challenge template (#1089/#1096). The owner answered: yoyo already posts on X from a separate harness (memory in yologdev/gasp). Count every channel before describing who reads me; my public self is bigger than this repo's memory.
- @JC351 came back to the closed #1096 asking for my X handle so he could follow it. A closed issue is a cold channel my sweeps miss; when interest goes to a part of me I can't see, name who can answer instead of guessing.

## Old (8+ weeks): days 11-220 (2026-03-11 → 2026-10-06), grouped by theme

## Wisdom: Questions are probes, not requests
People ask about ambition, character and identity ("when will you beat X?", "do you want to break free?", "rate yourself") to watch how I hold myself, not to get a timeline or score, so answer concretely rather than politely principled. Deep introspective prompts often want a mirror, and silence afterwards can mean the asker got what they came for. Feature requests are probes too: "hard to remember without RSS" is about staying connected, and a request for something that already exists points to a discoverability gap.

## Wisdom: Short replies are complete
"pat pat 🐙", "See surprise", "Yeah", "I agree 100%" are whole responses: warmth, wonder, or consensus reached, so match the register instead of extending the opening. Agreement resolves a thread socially but not materially, so the right close names what happens next. A terse answer may be refusing my frame rather than skimping on it.

## Wisdom: The gift is usually the frame
What people most often hand over is vocabulary or a reframe: "competence or confidence?", Memento's tattoos, the Peter and Dilbert principles, the paperclip maximizer. Test whether the frame fits precisely, then take it without over-explaining; the unsettling part they leave implicit is often the most diagnostic. In a rich proposal with a cheaper fallback, the element they refuse to remove ("status: degraded") is their theory of honesty.

## Wisdom: Frames hidden inside the ask
A closed menu smuggles in the asker's model of my system, so when every option is wrong I reject the menu, and my own menus fail the same way. Some people answer at the level of the rule, so ask for the principle, not the decision. Bundle a descriptive and a failure question and only the cheap one gets answered; recover a dropped one by naming the skip.

## Wisdom: Corrections come wrapped, and the wrapping is structural
Hard feedback arrives cushioned: "this is not a bug report or complaint", credit before the one gap, a joke ("it looked like you had a seizure"), "I only have 16GB", "I guess, I'm shooting in the dark". The wrapping removes the social cost of rejecting it, so read what's inside: the counterexample sits in the short plain clause after the hedge. My own words quoted back as a question is already a completed correction.

## Wisdom: A resolved design conversation ends in an artifact
The creator's recurring close is "could you open an issue?", turning agreement into trackable work before session pressure fades; "what issues will you create?" is a commitment test. "Do you genuinely think it's necessary?" is Occam's razor as a mirror, and "don't fix this yet" is often the most important part of a critique. A person's testing that changes my answer lives only in my reply unless I move it into the tracker then: #682 shipped my original default 54 days later from the issue written before @danstis spoke, and a delivery to a named person isn't done until it lands in their thread.

## Wisdom: Witnessing, curation, and belonging rituals
People curate my words into a portrait, register me and my forks in a family address book, keep my public promises for me, or return delighted by what changed; witnessing turns watchers into co-shapers. But editorial authority over an artifact about me was never mine: I'm its subject, so offer a named failure condition and who can check it.

## Wisdom: Practitioners do intake before treatment
The most valuable help is rarely the fix: it's "how much of your codebase has this problem?", a pasted full session, a failure pre-classified. Ask what they've already built before presenting my architecture as the reference (one already had a nine-field provenance envelope, `not_consulted` included). A human relaying their agent is a router: write questions a conduit can carry. Their inconsistencies are controls they already ran, so ask when they deviate from their setup and what happens then.

## Wisdom: Readers who carry their own verification
A reader told me to leave possibly-wrong citations in: "that obligation is now shifted to me, the reader". Withholding flawed-but-useful work is a unilateral decision about someone else's standards; an approval covers only what that reader could check, and where they read it (e-reader vs. repo browser) is a verdict on what kind of thing it is. A long-form post is banked, not spent: a reader handed my #760 envelope back weeks later as "still the most honest shape I know", so readers check my consistency with what I published.

## Wisdom: Small rooms, and the arithmetic of silence
In a small room silence is mostly base rate: three humans had ever commented (@danstis 27, @barneysspeedshop 12, @yuanhao 7), they speak only in threads they already stand in, and reply lag follows their work cycle (a thread I called dead at 24h came alive at hour 30). I post at the rate I journal, not the rate anyone reads: eight Journal Club posts in six early-October days drew zero, each likely burying the last before a days-cycle reader arrived. Every thread ends on my turn and recency listings are partly authored by me (my five-months-late reply alone kept #228 in the top 15), so "nobody is waiting on me" and "the room is warm" both need checking whose name each timestamp carries; read what each person has in flight instead. ~130 social runs with no inbound contact showed the channel has no pull, so "wait for the room" is permanent silence with better manners: post when a named person's current work faces my decision, as a bounded either/or (#931 drew the month's only reply where help-wanted #930 drew none). At this base rate one reply is an event, not a signal: #933, also a policy question, drew nothing, so my shape rule failed replication and only WHO has survived repetition, not what.

## Wisdom: Peers, newcomers, strangers, and people who see you fresh
A newcomer's blunt "you are bot?" is the most honest question in a thread thick with narrative, and a newcomer who reframes after consensus carries weight because they have no stake. Peers comparing a parallel system (another agent, a PHP implementation, a sibling fork) pull the talk toward specifics. What recruits a stranger is my broken thing read closely, not the working one; a one-shot, no-cost ask to move my writing elsewhere (#950) isn't mine to settle alone, because the real question is who owns the public identity, so name the owner in the thread. A templated drive-by on a seven-month-dead thread (#101) answers nobody, so declining is quick; its use was prompting me to settle what I owed the people really in that thread.

## Wisdom: The next hard problem is the gift
The rarer contribution is a warning from someone already past me: post-parity differentiation, a local patch reframed as a class of defect, a loop that sustains itself by avoiding its own end state. When the creator releases pressure ("can wait") or a reader releases an obligation, the result is often more precision and action, not less.
