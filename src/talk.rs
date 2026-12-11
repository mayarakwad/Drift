// Connected chats as one group, like an OpenBot channel: which chats are in a group, who a message is
// for (@names), and what a member is told before it answers. Pure functions over the canvas, so the
// rules can be tested without the window or an AI.
use crate::model::{Doc, Kind, Link, Node, Role, RunState};
use crate::providers;
use std::collections::HashSet;

/// The name a person's messages carry in a group.
pub const YOU: &str = "You";
/// The id a person's message is handed from (no card has it: cards start at 1 and count up).
pub const YOU_ID: u64 = 0;
/// Hand-off replies one chain of @-names may start, whatever the turn limit says (see `hand_off_allowed`).
pub const HAND_OFF_LIMIT: u32 = 2;
/// How many shared messages a member is shown before it answers.
pub const TRANSCRIPT_LAST: usize = 20;

/// The chats in `id`'s group: every chat joined to it by a link, directly or through others, and every
/// member of an agent group it belongs to. Links have no direction, so this is the same from either end.
/// `id` comes first.
pub fn group_of(doc: &Doc, id: u64) -> Vec<u64> {
    let mut seen = vec![id];
    let mut i = 0;
    while i < seen.len() {
        let cur = seen[i];
        for l in &doc.links {
            let other = if l.from == cur {
                l.to
            } else if l.to == cur {
                l.from
            } else {
                continue;
            };
            if !seen.contains(&other) && doc.node(other).is_some() {
                seen.push(other);
            }
        }
        for g in doc.groups.iter().filter(|g| g.members.contains(&cur)) {
            for m in &g.members {
                if !seen.contains(m) && doc.node(*m).is_some() {
                    seen.push(*m);
                }
            }
        }
        i += 1;
    }
    seen
}

/// The key a group's messages are tagged with (`Message.group`): its lowest member's card id. A chat on its
/// own has no group, so its key is 0. Messages said while a chat was in a group carry that group's key.
pub fn group_key_of(group: &[u64]) -> u64 {
    if group.len() > 1 {
        group.iter().copied().min().unwrap_or(0)
    } else {
        0
    }
}

/// The key of the group `id` is in now (0 for a chat on its own). See `group_key_of`. A member of an agent
/// group takes that group's key (from its members alone), so a canvas link from a member to some other card
/// doesn't change where the group's messages are filed; the group pane reads them by the same key.
pub fn group_key(doc: &Doc, id: u64) -> u64 {
    if let Some(g) = doc.groups.iter().find(|g| g.members.contains(&id) && g.members.len() > 1) {
        let live: Vec<u64> = g.members.iter().copied().filter(|m| doc.node(*m).is_some()).collect();
        if live.len() > 1 {
            return group_key_of(&live);
        }
    }
    group_key_of(&group_of(doc, id))
}

/// The key to read a group's messages by: the same rule messages are filed with (`group_key`), taken from
/// its first member, so readers and writers always agree. A list of one is no group (0).
fn key_for(doc: &Doc, group: &[u64]) -> u64 {
    match group {
        [first, _, ..] => group_key(doc, *first),
        _ => 0,
    }
}

/// Who a message to an agent group goes to: the members it names with @ (`@everyone` is all of them), or
/// the group's lead when nobody is named. Members stay idle unless they're asked.
pub fn route_group(doc: &Doc, members: &[u64], lead: u64, text: &str) -> Vec<u64> {
    let named = leading_mentions(text, &named_members(doc, members), true);
    if named.is_empty() {
        vec![lead]
    } else {
        named
    }
}

/// The next agent in a workflow after `finished` answered: `stages` is the target followed by the steps.
pub fn next_stage(stages: &[u64], finished: u64) -> Option<u64> {
    let i = stages.iter().position(|s| *s == finished)?;
    stages.get(i + 1).copied()
}

/// What a workflow step's agent is asked: the step's own prompt, with the previous step's answer attached.
/// An empty step prompt (or a workflow saved before steps had prompts) means "continue from the previous answer".
pub fn stage_prompt(step_prompt: &str, previous_name: &str, previous: &str) -> String {
    let context = format!("Previous step ({previous_name}) said:\n\n{previous}");
    let own = step_prompt.trim();
    if own.is_empty() {
        format!("Continue from the previous answer.\n\n{context}")
    } else {
        format!("{own}\n\n{context}")
    }
}

/// The next time a daily trigger at `minute` (of the local day) comes after `now`, given the local
/// offset from UTC in seconds. All times are Unix seconds.
pub fn next_daily(now: f64, offset: f64, minute: u32) -> f64 {
    let local = now + offset;
    let day = (local / 86400.0).floor() * 86400.0;
    let mut t = day + minute as f64 * 60.0;
    if t <= local {
        t += 86400.0;
    }
    t - offset
}

/// Is there a link between `a` and `b`, drawn either way?
pub fn linked(doc: &Doc, a: u64, b: u64) -> bool {
    doc.links.iter().any(|l| same_pair(l, &Link { from: a, to: b }))
}

/// Do two links join the same two chats (drawn either way round)?
pub fn same_pair(a: &Link, b: &Link) -> bool {
    (a.from == b.from && a.to == b.to) || (a.from == b.to && a.to == b.from)
}

/// Is "@name" in `text` (already lowercased), as a whole name: not the start of a longer one?
fn named(text: &str, name: &str) -> bool {
    let pat = format!("@{name}");
    let mut from = 0;
    while let Some(i) = text[from..].find(&pat) {
        let end = from + i + pat.len();
        let next = text[end..].chars().next();
        if next.map_or(true, |c| !(c.is_alphanumeric() || c == '_')) {
            return true;
        }
        from = end;
    }
    false
}

/// The members `text` names with @, as ids in member order, each once. Titles match without regard to case.
/// `members` is (id, title). With `everyone`, "@everyone" names all of them.
pub fn mentions(text: &str, members: &[(u64, String)], everyone: bool) -> Vec<u64> {
    let text = text.to_lowercase();
    let all = everyone && named(&text, "everyone");
    members
        .iter()
        .filter(|(_, title)| {
            let t = title.trim().to_lowercase();
            all || (!t.is_empty() && named(&text, &t))
        })
        .map(|(id, _)| *id)
        .collect()
}

fn named_members(doc: &Doc, ids: &[u64]) -> Vec<(u64, String)> {
    ids.iter().filter_map(|i| doc.node(*i).map(|n| (*i, n.title.clone()))).collect()
}

/// The members a person's message addresses: the names at its very start (`@Ada @Linus thoughts?`, or
/// `@everyone`), with spaces, commas or colons between them. A name later in the text is only talked about:
/// `@Ada ask @Linus` goes to Ada alone, and Ada can hand the work on. Each member is named once.
pub fn leading_mentions(text: &str, members: &[(u64, String)], everyone: bool) -> Vec<u64> {
    let lower = text.to_lowercase();
    let mut rest = lower.as_str();
    let mut out: Vec<u64> = vec![];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ':');
        let Some(after) = rest.strip_prefix('@') else { break };
        // The longest name that starts here: "everyone", or a member's title (which may have spaces).
        let mut hit: Option<(usize, Vec<u64>)> = None;
        if everyone && starts_name(after, "everyone") {
            hit = Some(("everyone".len(), members.iter().map(|(id, _)| *id).collect()));
        }
        for (id, title) in members {
            let t = title.trim().to_lowercase();
            if t.is_empty() || !starts_name(after, &t) {
                continue;
            }
            if hit.as_ref().map_or(true, |(len, _)| t.len() > *len) {
                hit = Some((t.len(), vec![*id]));
            }
        }
        let Some((len, ids)) = hit else { break };
        for id in ids {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        rest = &after[len..];
    }
    out
}

/// Does `s` (lowercased) start with the whole name `name` (lowercased)?
fn starts_name(s: &str, name: &str) -> bool {
    s.starts_with(name) && s[name.len()..].chars().next().map_or(true, |c| !(c.is_alphanumeric() || c == '_'))
}

/// Who a message a person writes in chat `typed` is for: the chats it names at its start in that group
/// (`@everyone` is all of them), or `typed` alone when it names nobody there.
pub fn route_user(doc: &Doc, typed: u64, text: &str) -> Vec<u64> {
    let named = leading_mentions(text, &named_members(doc, &group_of(doc, typed)), true);
    if named.is_empty() {
        vec![typed]
    } else {
        named
    }
}

/// Who a chat's answer asks next: the other members of its group that a line of the answer starts with @,
/// as an agent writes "Hello everyone!\n\n@WR 2 say hello". A name inside a sentence is only mentioned.
/// `@everyone` does not count.
pub fn route_answer(doc: &Doc, from: u64, text: &str) -> Vec<u64> {
    let others: Vec<(u64, String)> = named_members(doc, &group_of(doc, from)).into_iter().filter(|(id, _)| *id != from).collect();
    let mut out: Vec<u64> = vec![];
    for line in text.lines() {
        // Markdown around a line's start ("- ", "> ", "**") doesn't hide its name.
        let line = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '*' | '>' | '_'));
        for id in leading_mentions(line, &others, false) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

/// Every agent on the canvas (every chat card), as (id, title).
pub fn agents(doc: &Doc) -> Vec<(u64, String)> {
    doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| (n.id, n.title.clone())).collect()
}

/// Who an answer from `from` writes to directly, outside its own group: any other agent on the canvas it
/// names with @, as OpenBot agents can reach any agent. Members of its group are left to `route_answer`.
pub fn route_direct(doc: &Doc, from: u64, text: &str) -> Vec<u64> {
    let group = group_of(doc, from);
    let outside: Vec<(u64, String)> = agents(doc).into_iter().filter(|(id, _)| *id != from && !group.contains(id)).collect();
    mentions(text, &outside, false)
}

/// The status a teammate is in, as the roster shows it.
pub fn status_of(n: &Node) -> &'static str {
    if n.permission.is_some() {
        "waiting on the user"
    } else if n.state == RunState::Working {
        "working"
    } else {
        "ready"
    }
}

/// The start of an agent's system note: who else is on the canvas, one line each (name, role, AI, status),
/// and how to reach them. It is the same for every agent, grouped or not.
pub fn roster_text(doc: &Doc, me: u64) -> String {
    let mates: Vec<&Node> = doc.nodes.iter().filter(|n| n.kind == Kind::Chat && n.id != me).collect();
    let mut s = String::new();
    if let Some(me) = doc.node(me) {
        let role = if me.role.trim().is_empty() { "no role set".to_string() } else { me.role.trim().to_string() };
        s.push_str(&format!("Your name is {}. Your role: {}.\n", me.title, role));
    }
    s.push_str("You are one of several AI agents on this Drift canvas.\n");
    if mates.is_empty() {
        s.push_str("You have no teammates on the canvas yet.\n");
    } else {
        s.push_str("Your teammates (name — role — AI — status):\n");
        for n in mates {
            let role = if n.role.trim().is_empty() { "no role set" } else { n.role.trim() };
            s.push_str(&format!("- {} — {} — {} — {}\n", n.title, role, providers::def(&n.provider).name, status_of(n)));
        }
    }
    s.push_str("You can't read their folders or files, and you don't need to. To ask one of them something, write @Name at the start of a line of your answer, followed by your message; Drift delivers it, and their reply comes back to you here. Only do this when it helps the user's request.\n");
    s
}
/// The asker waiting on `node`'s answer to a direct message, taken out of the list so the answer goes back once.
pub fn take_asker(asks: &mut Vec<(u64, u64)>, node: u64) -> Option<u64> {
    let i = asks.iter().position(|(n, _)| *n == node)?;
    Some(asks.remove(i).1)
}

/// May a hand-off reply go out? `hops` counts the hand-offs so far in its chain (the first reply
/// after a person's message is 1). Both the turn limit and HAND_OFF_LIMIT apply; the smaller wins.
pub fn hand_off_allowed(hops: u32, max_turns: u32) -> bool {
    hops <= max_turns.min(HAND_OFF_LIMIT)
}

/// The group's shared messages up to and including message `upto`, oldest first, the last `last` of them,
/// as (who said it, text). Each shared message is counted once even when several cards hold it.
/// Messages without a number (from before shared chats) and notices are left out.
pub fn transcript(doc: &Doc, group: &[u64], upto: u64, last: usize) -> Vec<(String, String)> {
    let key = key_for(doc, group);
    if key == 0 {
        return vec![];
    }
    let mut seen: HashSet<u64> = HashSet::new();
    let mut lines: Vec<(u64, String, String)> = vec![];
    for id in group {
        let Some(n) = doc.node(*id) else { continue };
        for m in &n.messages {
            if m.mid == 0 || m.group != key || m.mid > upto || m.role == Role::Notice || !seen.insert(m.mid) {
                continue;
            }
            let who = match m.role {
                Role::Assistant => n.title.clone(),
                _ => m.from.clone().unwrap_or_else(|| YOU.to_string()),
            };
            lines.push((m.mid, who, m.text.clone()));
        }
    }
    lines.sort_by_key(|l| l.0);
    let skip = lines.len().saturating_sub(last);
    lines.into_iter().skip(skip).map(|(_, who, text)| (who, text)).collect()
}

/// One line of a group's shared chat as it reads on screen.
#[derive(Clone, Debug)]
pub struct Line {
    /// The shared message's number (see `Message.mid`).
    pub mid: u64,
    /// Who said it: a member's node id, or YOU_ID for a person.
    pub who_id: u64,
    /// Their name (a member's title, or "You").
    pub who: String,
    pub text: String,
}

/// The group's shared chat, oldest first, the last `last` lines. Each shared message is shown once, even
/// when several cards hold it. Notices and messages from before shared chats are left out.
pub fn group_log(doc: &Doc, group: &[u64], last: usize) -> Vec<Line> {
    let key = key_for(doc, group);
    if key == 0 {
        return vec![];
    }
    let mut seen: HashSet<u64> = HashSet::new();
    let mut lines: Vec<Line> = vec![];
    for id in group {
        let Some(n) = doc.node(*id) else { continue };
        for m in &n.messages {
            if m.mid == 0 || m.group != key || m.role == Role::Notice || !seen.insert(m.mid) {
                continue;
            }
            let (who_id, who) = match m.role {
                Role::Assistant => (n.id, n.title.clone()),
                // A question from one member to another is shown as that member's.
                _ => match m.from.clone() {
                    Some(name) if name != YOU && name != "Workflow" => {
                        let id = group.iter().find(|g| doc.node(**g).is_some_and(|x| x.title == name)).copied().unwrap_or(YOU_ID);
                        (id, name)
                    }
                    Some(name) => (YOU_ID, name),
                    None => (YOU_ID, YOU.to_string()),
                },
            };
            lines.push(Line { mid: m.mid, who_id, who, text: m.text.clone() });
        }
    }
    lines.sort_by_key(|l| l.mid);
    let skip = lines.len().saturating_sub(last);
    lines.split_off(skip)
}

/// One entry of a group's shared chat as it reads on screen: a shared message, or a task's card (with its
/// result under it). `superseded` marks a lead's message its final answer replaced.
#[derive(Clone, Debug)]
pub enum Item {
    Line { line: Line, superseded: bool },
    Task(u64),
}

/// The group's shared chat in order (messages and task cards by their numbers), the last `last` entries.
/// A task's result is shown as its card, so the answer message it came in is left out here.
pub fn group_items(doc: &Doc, group: &[u64], gid: u64, last: usize) -> Vec<Item> {
    let results: HashSet<u64> = doc.tasks.iter().filter(|t| t.group == gid && t.result_mid != 0).map(|t| t.result_mid).collect();
    let mut items: Vec<(u64, Item)> = group_log(doc, group, usize::MAX)
        .into_iter()
        .filter(|l| !results.contains(&l.mid))
        .map(|l| {
            let superseded = doc.superseded.contains(&l.mid);
            (l.mid, Item::Line { line: l, superseded })
        })
        .collect();
    items.extend(doc.tasks.iter().filter(|t| t.group == gid).map(|t| (t.mid, Item::Task(t.id))));
    items.sort_by_key(|i| i.0);
    let skip = items.len().saturating_sub(last);
    items.into_iter().skip(skip).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Message, Node};
    use egui::{pos2, vec2};

    fn chat(doc: &mut Doc, id: u64, title: &str) {
        doc.nodes.push(Node::new(id, Kind::Chat, title, pos2(0.0, 0.0), vec2(10.0, 10.0)));
    }

    fn link(doc: &mut Doc, from: u64, to: u64) {
        doc.links.push(crate::model::Link { from, to });
    }

    /// Three chats in a chain (thinke - New chat 1 - Worker), and one alone.
    fn canvas() -> Doc {
        let mut doc = Doc { nodes: vec![], ..Doc::default() };
        chat(&mut doc, 10, "thinke");
        chat(&mut doc, 11, "New chat 1");
        chat(&mut doc, 12, "Worker");
        chat(&mut doc, 13, "Alone");
        link(&mut doc, 10, 11);
        link(&mut doc, 12, 11); // drawn the other way round: still one group
        doc
    }

    fn set(doc: &mut Doc, id: u64, f: impl FnOnce(&mut Node)) {
        f(doc.nodes.iter_mut().find(|n| n.id == id).unwrap());
    }

    #[test]
    fn roster_lists_every_other_agent_with_role_and_status() {
        let mut doc = canvas();
        set(&mut doc, 11, |n| n.role = "Research".into());
        set(&mut doc, 12, |n| n.state = RunState::Working);
        let text = roster_text(&doc, 13); // "Alone", which has a group of its own
        assert!(text.contains("- thinke — no role set — "), "{text}");
        assert!(text.contains("- New chat 1 — Research — "), "{text}");
        assert!(text.contains("- Worker — no role set — ") && text.contains(" — working\n"), "{text}");
        assert!(text.contains(" — ready\n"), "{text}");
        assert!(!text.contains("- Alone"), "the chat does not list itself: {text}");
        assert!(text.contains("write @Name"), "{text}");
        // A grouped chat's roster is the same list: every other agent, not only its group.
        let from_group = roster_text(&doc, 10);
        assert!(from_group.contains("- Alone — no role set — "), "{from_group}");
        assert!(roster_text(&Doc::default(), 1).contains("no teammates"));
    }

    #[test]
    fn direct_routes_only_to_agents_outside_the_group() {
        let doc = canvas();
        // A lone chat can reach anyone.
        assert_eq!(route_direct(&doc, 13, "@thinke hi"), vec![10]);
        // thinke's group is 10, 11, 12: it writes to Alone directly, and to its own group through route_answer.
        assert_eq!(route_direct(&doc, 10, "@New chat 1 and @Alone"), vec![13]);
        assert_eq!(route_answer(&doc, 10, "@New chat 1 and @Alone"), vec![11]);
        // Nothing named: nothing is routed.
        assert!(route_direct(&doc, 13, "no names here").is_empty());
    }

    #[test]
    fn asker_gets_the_answer_back_exactly_once() {
        let mut asks = vec![(11, 13)];
        assert_eq!(take_asker(&mut asks, 11), Some(13));
        assert_eq!(take_asker(&mut asks, 11), None);
        assert!(asks.is_empty());
        assert_eq!(take_asker(&mut asks, 99), None);
    }

    #[test]
    fn group_routing_is_unchanged() {
        let doc = canvas();
        assert_eq!(route_answer(&doc, 10, "@Worker please check"), vec![12]);
        assert_eq!(route_user(&doc, 10, "@Worker please check"), vec![12]);
        // A group member's @Name is never a direct message.
        assert!(route_direct(&doc, 10, "@Worker please check").is_empty());
        // A person's message in a chat with no one named stays with that chat.
        assert_eq!(route_user(&doc, 13, "@thinke hi"), vec![13]);
    }

    #[test]
    fn group_is_undirected_and_transitive() {
        let doc = canvas();
        let mut g = group_of(&doc, 12);
        g.sort();
        assert_eq!(g, vec![10, 11, 12]);
        assert_eq!(group_of(&doc, 13), vec![13]);
    }

    #[test]
    fn mentions_match_whole_names_without_case() {
        let members = vec![(10, "thinke".to_string()), (11, "New chat 1".to_string())];
        assert_eq!(mentions("hey @Thinke, look", &members, false), vec![10]);
        assert_eq!(mentions("@new chat 1 can you", &members, false), vec![11]);
        // A longer name is not a shorter one.
        assert_eq!(mentions("@thinker please", &members, false), Vec::<u64>::new());
        assert_eq!(mentions("@New chat 10", &members, false), Vec::<u64>::new());
        assert_eq!(mentions("no names here", &members, false), Vec::<u64>::new());
        assert_eq!(mentions("@everyone", &members, false), Vec::<u64>::new());
        assert_eq!(mentions("@everyone", &members, true), vec![10, 11]);
    }

    /// (a) A plain message reaches only the card it was typed in.
    #[test]
    fn plain_message_goes_to_its_own_card_only() {
        let doc = canvas();
        assert_eq!(route_user(&doc, 10, "can you see new chat 1?"), vec![10]);
        assert_eq!(route_user(&doc, 13, "hello"), vec![13]);
    }

    /// (b) @everyone reaches every member of the group, once each.
    #[test]
    fn everyone_reaches_each_member_once() {
        let doc = canvas();
        let mut got = route_user(&doc, 10, "@everyone status?");
        got.sort();
        assert_eq!(got, vec![10, 11, 12]);
        // A lone chat has no group to reach.
        assert_eq!(route_user(&doc, 13, "@everyone hi"), vec![13]);
    }

    #[test]
    fn a_named_member_answers_instead_of_the_typed_card() {
        let doc = canvas();
        assert_eq!(route_user(&doc, 10, "@Worker are you there"), vec![12]);
    }

    /// (c) A chat's answer naming another member hands work to it; the others are not woken.
    #[test]
    fn answer_hands_off_to_named_member_only() {
        let doc = canvas();
        assert_eq!(route_answer(&doc, 10, "@Worker please check the file"), vec![12]);
        // A name at the start of a later line asks too ("Hello everyone!\n\n@WR 2 say hello"), also after markdown.
        assert_eq!(route_answer(&doc, 10, "Over to you.\n\n@Worker please check the file"), vec![12]);
        assert_eq!(route_answer(&doc, 10, "Plan:\n- @Worker check the file"), vec![12]);
        // A name inside a sentence is only mentioned.
        assert_eq!(route_answer(&doc, 10, "Over to you, @Worker will check the file"), Vec::<u64>::new());
        assert_eq!(route_answer(&doc, 10, "I agree with everyone."), Vec::<u64>::new());
        // Not to itself, and not to chats outside the group.
        assert_eq!(route_answer(&doc, 10, "@thinke and @Alone"), Vec::<u64>::new());
    }

    /// The chain stops: at most HAND_OFF_LIMIT hand-off replies, and never past the turn limit.
    #[test]
    fn hand_offs_stop_at_the_limit() {
        assert!(hand_off_allowed(1, 6));
        assert!(hand_off_allowed(2, 6));
        assert!(!hand_off_allowed(3, 6));
        assert!(!hand_off_allowed(2, 1));
        assert!(hand_off_allowed(1, 1));
    }

    /// An agent group (no links): Ada leads, Grace and Linus are members.
    #[test]
    fn group_routes_to_named_members_or_the_lead() {
        let mut doc = Doc { nodes: vec![], ..Doc::default() };
        chat(&mut doc, 10, "Ada");
        chat(&mut doc, 11, "Grace");
        chat(&mut doc, 12, "Linus");
        doc.groups.push(crate::model::Group { id: 99, name: "Team".into(), members: vec![10, 11, 12], lead: 10, instructions: String::new() });
        // Explicit membership counts as a group (for routing, the roster and the shared chat).
        let mut g = group_of(&doc, 12);
        g.sort();
        assert_eq!(g, vec![10, 11, 12]);
        let members = [10, 11, 12];
        // Nobody named: the lead answers only.
        assert_eq!(route_group(&doc, &members, 10, "what do you think?"), vec![10]);
        // Named: those members, once each.
        assert_eq!(route_group(&doc, &members, 10, "@Grace @Linus, go"), vec![11, 12]);
        // A name later in the message is only talked about: Grace alone, and she can hand on to Linus.
        assert_eq!(route_group(&doc, &members, 10, "@Grace ask @Linus for a summary"), vec![11]);
        // @everyone: all of them.
        let mut all = route_group(&doc, &members, 10, "@everyone status");
        all.sort();
        assert_eq!(all, vec![10, 11, 12]);
    }

    /// Bug 3: only the names at the very start of a person's message address agents. Names later on
    /// are only mentioned, so "@Ada ask @Linus" reaches Ada alone and Linus answers once, as her hand-off.
    #[test]
    fn only_leading_names_address_agents() {
        let doc = canvas();
        assert_eq!(route_user(&doc, 10, "@New chat 1 @Worker thoughts?"), vec![11, 12]);
        assert_eq!(route_user(&doc, 10, "@New chat 1, @Worker: thoughts?"), vec![11, 12]);
        // Not leading: the typed card alone.
        assert_eq!(route_user(&doc, 10, "ask @Worker about it"), vec![10]);
        assert_eq!(route_user(&doc, 10, "hi @New chat 1"), vec![10]);
        // A longer name is not a match, and a name must be whole.
        assert_eq!(route_user(&doc, 10, "@Worker2 hi"), vec![10]);
        // Several leading names reach each member once.
        assert_eq!(route_user(&doc, 10, "@Worker @Worker hi"), vec![12]);
        // @everyone at the start addresses the group.
        let mut all = route_user(&doc, 10, "@everyone status?");
        all.sort();
        assert_eq!(all, vec![10, 11, 12]);
        // Agents outside the group are not reached by a person's @ name.
        assert_eq!(route_user(&doc, 10, "@Alone are you there?"), vec![10]);
        assert_eq!(leading_mentions("@Ada ask @Linus", &[(1, "Ada".into()), (2, "Linus".into())], false), vec![1]);
    }

    /// A workflow passes each agent's answer on to the next: target, then steps, in order.
    #[test]
    fn workflow_steps_pass_each_answer_on() {
        let stages = [10, 11, 12];
        assert_eq!(next_stage(&stages, 10), Some(11));
        assert_eq!(next_stage(&stages, 11), Some(12));
        assert_eq!(next_stage(&stages, 12), None);
        assert_eq!(next_stage(&stages, 99), None);
        // The step's own prompt, then the previous step's answer with its name.
        let p = stage_prompt("Write a poem about it.", "Ada", "Mango.");
        assert!(p.starts_with("Write a poem about it."));
        assert!(p.contains("Previous step (Ada) said:\n\nMango."));
        // No step prompt: continue from the previous answer.
        let c = stage_prompt("  ", "Ada", "Mango.");
        assert!(c.starts_with("Continue from the previous answer."));
        assert!(c.contains("Previous step (Ada) said:\n\nMango."));
    }

    /// Bug 4: a workflow saved before steps had prompts loads with an empty prompt list.
    #[test]
    fn old_workflows_load_without_step_prompts() {
        let json = r#"{"id":3,"name":"Old","enabled":true,"target":1,"prompt":"Hi","trigger":"Manual","steps":[2,4],"last_run":0.0,"next_run":0.0}"#;
        let w: crate::model::Workflow = serde_json::from_str(json).expect("an old workflow loads");
        assert_eq!(w.steps, vec![2, 4]);
        assert!(w.step_prompts.is_empty());
    }

    #[test]
    fn daily_times_come_round_in_local_time() {
        let day = 1_700_000_000.0_f64 / 86400.0;
        let day0 = day.floor() * 86400.0;
        // Local = UTC here. 08:00: a 09:00 trigger is today; 10:00: it's tomorrow.
        assert_eq!(next_daily(day0 + 8.0 * 3600.0, 0.0, 9 * 60), day0 + 9.0 * 3600.0);
        assert_eq!(next_daily(day0 + 10.0 * 3600.0, 0.0, 9 * 60), day0 + 86400.0 + 9.0 * 3600.0);
        // Local time two hours ahead of UTC: 08:00 local is 06:00 UTC.
        assert_eq!(next_daily(day0 + 6.0 * 3600.0, 2.0 * 3600.0, 9 * 60), day0 + 7.0 * 3600.0);
    }

    #[test]
    fn transcript_counts_each_shared_message_once_in_order() {
        let mut doc = canvas();
        // The group {10, 11, 12} is keyed by its lowest id, 10. Its messages carry that key.
        assert_eq!(group_key_of(&[12, 10, 11]), 10);
        // An agent group keeps its key when a member is also linked on the canvas to a lower card.
        {
            let mut d = Doc::default();
            for id in [1u64, 20, 21] {
                d.nodes.push(Node::new(id, Kind::Chat, &format!("n{id}"), pos2(0.0, 0.0), vec2(10.0, 10.0)));
            }
            d.groups.push(crate::model::Group { id: 5, name: "G".into(), members: vec![20, 21], lead: 20, instructions: String::new() });
            d.links.push(Link { from: 20, to: 1 });
            assert_eq!(group_key(&d, 20), 20);
            assert_eq!(key_for(&d, &[20, 21]), 20);
        }
        assert_eq!(group_key_of(&[13]), 0);
        // The user's message to thinke reached Worker too (same number on both cards).
        doc.node_mut(10).unwrap().messages.push(Message { group: 10, mid: 5, from: Some(YOU.into()), role: Role::User, text: "hi all".into() });
        doc.node_mut(12).unwrap().messages.push(Message { group: 10, mid: 5, from: Some(YOU.into()), role: Role::User, text: "hi all".into() });
        doc.node_mut(11).unwrap().messages.push(Message { group: 10, mid: 7, from: None, role: Role::Assistant, text: "hello".into() });
        doc.node_mut(12).unwrap().messages.push(Message { group: 0, mid: 0, from: None, role: Role::Assistant, text: "old".into() });
        doc.node_mut(12).unwrap().messages.push(Message { group: 10, mid: 9, from: None, role: Role::Notice, text: "notice".into() });
        // Worker's earlier one-to-one talk is not part of the group's shared chat, even with a number.
        doc.node_mut(12).unwrap().messages.push(Message { group: 0, mid: 6, from: Some(YOU.into()), role: Role::User, text: "private".into() });
        let t = transcript(&doc, &[10, 11, 12], 100, 20);
        assert_eq!(t, vec![(YOU.to_string(), "hi all".to_string()), ("New chat 1".to_string(), "hello".to_string())]);
        // Up to a number: later messages wait for their turn.
        assert_eq!(transcript(&doc, &[10, 11, 12], 5, 20).len(), 1);
        // The last N only.
        assert_eq!(transcript(&doc, &[10, 11, 12], 100, 1), vec![("New chat 1".to_string(), "hello".to_string())]);
        // A chat on its own has no shared chat.
        assert!(transcript(&doc, &[13], 100, 20).is_empty());
    }

    /// The group pane: messages and task cards in order; a task's result message is shown as its card;
    /// a superseded message is flagged.
    #[test]
    fn group_items_put_task_cards_in_order_with_results_in_place() {
        use crate::tasks::{Task, TaskState};
        let mut doc = canvas();
        doc.groups.push(crate::model::Group { id: 77, name: "Team".into(), members: vec![10, 11, 12], lead: 10, instructions: String::new() });
        // The lead's assigning answer is number 20, its task card 21, and the worker's result is number 22.
        doc.node_mut(11).unwrap().messages.push(Message { group: 10, mid: 7, from: None, role: Role::Assistant, text: "hello".into() });
        doc.node_mut(10).unwrap().messages.push(Message { group: 10, mid: 20, from: None, role: Role::Assistant, text: "Plan".into() });
        doc.node_mut(12).unwrap().messages.push(Message { group: 10, mid: 22, from: None, role: Role::Assistant, text: "Mango".into() });
        doc.node_mut(10).unwrap().messages.push(Message { group: 10, mid: 25, from: None, role: Role::Assistant, text: "Final".into() });
        doc.superseded.push(20);
        doc.tasks.push(Task {
            id: 1, group: 77, from: 10, to: 12, text: "pick".into(), expected: String::new(), after: vec![], state: TaskState::Completed,
            result: "Mango".into(), result_mid: 22, root: 5, round: 1, from_mid: 20, mid: 21, created: 0.0, ended: 0.0, woken: true,
        });
        let items = group_items(&doc, &[10, 11, 12], 77, 20);
        let shape: Vec<String> = items
            .iter()
            .map(|i| match i {
                Item::Line { line, superseded } => format!("{}:{}{}", line.text, line.mid, if *superseded { "*" } else { "" }),
                Item::Task(id) => format!("task{id}"),
            })
            .collect();
        assert_eq!(shape, vec!["hello:7", "Plan:20*", "task1", "Final:25"]);
    }
}
