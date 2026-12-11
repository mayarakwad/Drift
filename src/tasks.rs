// Tasks in a group, like OpenBot's channel: a lead assigns work to members with tags in its answer, the
// members work in parallel, and the lead is woken with the results. Agents can't call Drift, so the
// protocol is tags in their answers: Drift parses them, hides them, and turns them into tasks and questions.
// Everything here is pure (no window, no AI), so the rules are unit-tested.
use serde::{Deserialize, Serialize};

/// Rounds of tasks one person's message may have for one lead (the lead is woken after each).
pub const MAX_ROUNDS: u32 = 3;
/// Tasks one person's message may have, across all leads.
pub const MAX_TASKS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    Queued,
    Working,
    Completed,
    Failed,
    Stopped,
}

impl TaskState {
    /// Has the task reached an end (done, failed or stopped)?
    pub fn ended(self) -> bool {
        matches!(self, TaskState::Completed | TaskState::Failed | TaskState::Stopped)
    }
}

/// A piece of work one member gives another (see the module note). Stored in the canvas.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    /// The group it belongs to (`Group.id`).
    pub group: u64,
    /// The member that assigned it (the lead, or a member that assigned sub-tasks).
    pub from: u64,
    /// The member that does it.
    pub to: u64,
    /// The brief: a standalone description of the work.
    pub text: String,
    /// What the result should look like.
    pub expected: String,
    /// Tasks that must be completed before this one starts.
    pub after: Vec<u64>,
    pub state: TaskState,
    /// The result (the assignee's final answer), or why it failed or stopped.
    pub result: String,
    /// The shared message number of the answer that is the result (0 = none yet).
    pub result_mid: u64,
    /// The person's message (its shared number) this task serves.
    pub root: u64,
    /// The round of tasks it belongs to (1 for the first round the assigner gave for `root`).
    pub round: u32,
    /// The shared message the assignment was made in.
    pub from_mid: u64,
    /// Its place in the shared chat (its card is shown after this number).
    pub mid: u64,
    /// When it was made and when it ended (Unix seconds, 0 = not yet).
    pub created: f64,
    pub ended: f64,
    /// Whether the assigner has been woken with this round's results (once per round).
    #[serde(default)]
    pub woken: bool,
}

/// One `<assign>` tag in an answer, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assign {
    /// The local label (`id`), for `after` in the same answer.
    pub label: String,
    pub to: String,
    pub after: Vec<String>,
    pub text: String,
    pub expected: String,
}

/// One `<ask>` tag in an answer: a short question for another member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub to: String,
    pub text: String,
}

/// An answer with its tags taken out: what the person reads, and what the tags asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub visible: String,
    pub assigns: Vec<Assign>,
    pub asks: Vec<Ask>,
}

/// Attributes of a tag: `key="value"`, `key='value'` or `key=value`. Keys are lowercased.
fn attrs(s: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut r = s.trim();
    while let Some(eq) = r.find('=') {
        let key = r[..eq].split_whitespace().last().unwrap_or("").to_lowercase();
        let after = r[eq + 1..].trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => match after[1..].find(q) {
                Some(end) => (after[1..1 + end].to_string(), &after[end + 2..]),
                None => (after[1..].to_string(), ""),
            },
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (after[..end].to_string(), &after[end..])
            }
        };
        if !key.is_empty() {
            out.push((key, value));
        }
        r = next.trim_start();
    }
    out
}

fn attr(list: &[(String, String)], name: &str) -> String {
    list.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim().to_string()).unwrap_or_default()
}

/// Splits the inside of an assign tag into its brief and its `<expected>` part (both trimmed).
fn brief_and_expected(body: &str) -> (String, String) {
    match body.find("<expected>") {
        Some(i) => {
            let brief = body[..i].to_string();
            let after = &body[i + "<expected>".len()..];
            match after.find("</expected>") {
                Some(j) => (brief, after[..j].trim().to_string()),
                None => (brief, after.trim().to_string()),
            }
        }
        None => (body.to_string(), String::new()),
    }
}

/// Reads an answer's tags. Complete `<assign>` and `<ask>` tags become Assign and Ask, with the tag markup
/// taken out of the visible text. A tag with no closing tag runs to the end of the answer. A malformed tag
/// (no `to`, or an empty brief or question) is not acted on; its text stays visible. Stray closing tags
/// (`</assign>`, `</ask>`, `</expected>`) are hidden. An unfinished opening tag hides the rest of the answer.
pub fn parse(s: &str) -> Parsed {
    let mut visible = String::new();
    let mut assigns: Vec<Assign> = vec![];
    let mut asks: Vec<Ask> = vec![];
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        visible.push_str(&rest[..lt]);
        let tail = &rest[lt..];
        if let Some(len) = ["</assign>", "</ask>", "</expected>"].iter().find(|c| tail.starts_with(*c)).map(|c| c.len()) {
            rest = &tail[len..];
            continue;
        }
        let name = ["assign", "ask"].into_iter().find(|n| {
            tail.strip_prefix('<').and_then(|t| t.strip_prefix(*n)).is_some_and(|t| t.starts_with(|c: char| c.is_whitespace() || c == '>'))
        });
        let Some(name) = name else {
            visible.push('<');
            rest = &tail[1..];
            continue;
        };
        let Some(gt) = tail.find('>') else {
            // An opening tag that never closes: the rest of the answer is markup, not text.
            rest = "";
            break;
        };
        let list = attrs(&tail[1 + name.len()..gt]);
        let body_all = &tail[gt + 1..];
        let close = format!("</{name}>");
        let (body, next) = match body_all.find(&close) {
            Some(c) => (&body_all[..c], &body_all[c + close.len()..]),
            None => (body_all, ""),
        };
        let to = attr(&list, "to");
        if name == "assign" {
            let (brief, expected) = brief_and_expected(body);
            let brief = brief.trim().to_string();
            if to.is_empty() || brief.is_empty() {
                visible.push_str(&brief);
            } else {
                let after = attr(&list, "after").split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
                assigns.push(Assign { label: attr(&list, "id"), to, after, text: brief, expected });
            }
        } else {
            let text = body.trim().to_string();
            if to.is_empty() || text.is_empty() {
                visible.push_str(&text);
            } else {
                asks.push(Ask { to, text });
            }
        }
        rest = next;
    }
    visible.push_str(rest);
    Parsed { visible: visible.trim().to_string(), assigns, asks }
}

/// A task the lead asked for, checked and ready to be made: the member it goes to, and the indices (into
/// the same list) of the tasks it waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub to: u64,
    pub text: String,
    pub expected: String,
    pub after: Vec<usize>,
}

/// Checks an answer's assignments. `members` are (id, title) of the group. Returns the round and the planned
/// tasks, or the reason none may be made (unknown member, unknown label, a loop, or a limit reached).
pub fn plan(members: &[(u64, String)], from: u64, assigns: &[Assign], existing: &[Task], root: u64) -> Result<(u32, Vec<Planned>), String> {
    let round = existing.iter().filter(|t| t.from == from && t.root == root).map(|t| t.round).max().unwrap_or(0) + 1;
    if round > MAX_ROUNDS {
        return Err(format!("This request already had {MAX_ROUNDS} rounds of tasks, so no more were made."));
    }
    let known = existing.iter().filter(|t| t.root == root).count();
    if known + assigns.len() > MAX_TASKS {
        return Err(format!("A request can have at most {MAX_TASKS} tasks, so these were not made."));
    }
    let mut out = vec![];
    for a in assigns {
        let want = a.to.trim().to_lowercase();
        let Some((id, _)) = members.iter().find(|(_, title)| title.trim().to_lowercase() == want) else {
            return Err(format!("No group member is called {}, so the tasks were not made.", a.to));
        };
        if *id == from {
            return Err("A member can't assign a task to itself, so the tasks were not made.".into());
        }
        let mut after = vec![];
        for label in &a.after {
            match assigns.iter().position(|x| x.label == *label) {
                Some(i) => after.push(i),
                None => return Err(format!("Task label \"{label}\" is not in this answer, so the tasks were not made.")),
            }
        }
        out.push(Planned { to: *id, text: a.text.clone(), expected: a.expected.clone(), after });
    }
    // A loop of tasks waiting for each other would never start.
    for i in 0..out.len() {
        let mut stack = out[i].after.clone();
        let mut seen = vec![];
        while let Some(j) = stack.pop() {
            if j == i {
                return Err("Tasks can't wait for each other in a loop, so the tasks were not made.".into());
            }
            if !seen.contains(&j) {
                seen.push(j);
                stack.extend(out[j].after.iter().copied());
            }
        }
    }
    Ok((round, out))
}

/// The queued tasks that may start now, one per member (a member does one task at a time): every task they
/// wait for is completed, and `free` says the member is free.
pub fn ready(tasks: &[Task], free: impl Fn(u64) -> bool) -> Vec<u64> {
    let mut picked: Vec<u64> = vec![];
    for t in tasks.iter().filter(|t| t.state == TaskState::Queued) {
        let deps_done = t.after.iter().all(|a| tasks.iter().any(|x| x.id == *a && x.state == TaskState::Completed));
        if deps_done && free(t.to) && !picked.iter().any(|p| tasks.iter().any(|x| x.id == *p && x.to == t.to)) {
            picked.push(t.id);
        }
    }
    picked
}

/// Queued tasks that can never start, because a task they wait for failed or was stopped (or is gone), with why.
pub fn blocked(tasks: &[Task]) -> Vec<(u64, String)> {
    tasks
        .iter()
        .filter(|t| t.state == TaskState::Queued)
        .filter_map(|t| {
            t.after.iter().find_map(|a| match tasks.iter().find(|x| x.id == *a) {
                Some(x) if x.state == TaskState::Failed || x.state == TaskState::Stopped => Some(x.state),
                None => Some(TaskState::Failed),
                _ => None,
            })
            .map(|s| {
                let why = if s == TaskState::Stopped { "stopped" } else { "failed" };
                (t.id, format!("Not started: a task it waited for {why}."))
            })
        })
        .collect()
}

/// Called when task `t` ends: if every task of its round (same assigner, same request, same round) has now
/// ended and the assigner has not been woken for it yet, marks them woken and returns the round's task ids.
/// So the assigner is woken once per round.
pub fn round_done(tasks: &mut [Task], t: u64) -> Option<Vec<u64>> {
    let me = tasks.iter().find(|x| x.id == t)?;
    let (from, root, round) = (me.from, me.root, me.round);
    let idx: Vec<usize> = tasks.iter().enumerate().filter(|(_, x)| x.from == from && x.root == root && x.round == round).map(|(i, _)| i).collect();
    if idx.iter().any(|i| !tasks[*i].state.ended()) || idx.iter().any(|i| tasks[*i].woken) {
        return None;
    }
    for i in &idx {
        tasks[*i].woken = true;
    }
    Some(idx.iter().map(|i| tasks[*i].id).collect())
}

/// The lead's protocol, sent with every message to a lead of an agent group (the prompt, not the note,
/// so it is never stale).
pub fn lead_protocol() -> &'static str {
    "You lead this group. A message with no @name comes to you. Plan it, then hand parts to members with tags in your answer: <assign to=\"Name\" id=\"a\" after=\"b\">a standalone brief with the context the member needs<expected>what to return</expected></assign>. Several assign tags are fine. id and after are your own labels: a task starts when the tasks it waits for are completed. After assigning, end your answer and wait: you'll be woken with the results. Never invent a member's result. Check the results before the final answer, which has no assign tags. Keep it short."
}

/// The protocol for a member of an agent group, sent with every message to it.
pub fn member_protocol() -> &'static str {
    "You work in this group under its lead. A task from the lead tells you what to do and what to return: do it yourself and answer only your part. Your answer is your result for the lead. To ask another member a short question first, write <ask to=\"Name\">question</ask>: you get one reply, then continue."
}

/// The prompt for a member that starts a task: who assigned it, the brief, what to return, and the shared chat.
pub fn task_prompt(assigner: &str, text: &str, expected: &str, shared: &str) -> String {
    let mut s = String::new();
    if !shared.trim().is_empty() {
        s.push_str(&format!("The shared chat so far (oldest first):\n\n{shared}\n"));
    }
    s.push_str(&format!("{assigner} assigned you this task:\n\n{text}\n"));
    if !expected.trim().is_empty() {
        s.push_str(&format!("\nExpected result: {expected}\n"));
    }
    s.push_str(&format!("\nDo this task yourself and answer only your part. Your answer is your result for {assigner}."));
    s
}

/// The prompt that wakes the assigner with its round's results. `results` are (assignee, state, result).
pub fn wake_prompt(results: &[(String, TaskState, String)], may_assign: bool) -> String {
    let mut s = String::from("The tasks you waited for have ended. Here are their states and results:\n\n");
    for (who, state, result) in results {
        let word = match state {
            TaskState::Completed => "completed",
            TaskState::Failed => "failed",
            TaskState::Stopped => "stopped",
            TaskState::Queued => "not started",
            TaskState::Working => "working",
        };
        let text = if result.trim().is_empty() { "(no result)".to_string() } else { result.trim().to_string() };
        s.push_str(&format!("- {who} ({word}): {text}\n"));
    }
    if may_assign {
        s.push_str("\nContinue the person's request with these results: check them, finish any part yourself, and give the final answer. If something is missing, you may assign another round of tasks; otherwise answer the person now, with no assign tags.");
    } else {
        s.push_str("\nContinue the person's request with these results: check them, finish any part yourself, and give the final answer now. No more tasks can be made.");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u64, to: u64, state: TaskState, after: Vec<u64>) -> Task {
        Task {
            id,
            group: 1,
            from: 10,
            to,
            text: format!("task {id}"),
            expected: String::new(),
            after,
            state,
            result: String::new(),
            result_mid: 0,
            root: 5,
            round: 1,
            from_mid: 6,
            mid: 7,
            created: 0.0,
            ended: 0.0,
            woken: false,
        }
    }

    fn assign(label: &str, to: &str, after: &[&str]) -> Assign {
        Assign { label: label.into(), to: to.into(), after: after.iter().map(|s| s.to_string()).collect(), text: "brief".into(), expected: String::new() }
    }

    #[test]
    fn tags_are_read_and_hidden() {
        let p = parse("Plan:\n<assign to=\"Worker 1\" id=\"a\">Pick fruits.<expected>Three names</expected></assign>\n<assign to='Worker 2' id=b after=a>Pick colours</assign>\nThen I wait.");
        assert_eq!(p.visible, "Plan:\n\n\nThen I wait.");
        assert!(!p.visible.contains('<'));
        assert_eq!(p.assigns.len(), 2);
        assert_eq!(p.assigns[0], Assign { label: "a".into(), to: "Worker 1".into(), after: vec![], text: "Pick fruits.".into(), expected: "Three names".into() });
        assert_eq!(p.assigns[1].after, vec!["a".to_string()]);
        assert_eq!(p.assigns[1].expected, "");
    }

    #[test]
    fn asks_are_read_and_hidden() {
        let p = parse("<ask to=\"Linus\">one line?</ask>ok");
        assert_eq!(p.asks, vec![Ask { to: "Linus".into(), text: "one line?".into() }]);
        assert_eq!(p.visible, "ok");
    }

    #[test]
    fn malformed_tags_are_not_acted_on_and_hidden() {
        // No target: nothing is assigned, the words stay, the markup goes.
        let p = parse("<assign>no target</assign> done");
        assert!(p.assigns.is_empty());
        assert_eq!(p.visible, "no target done");
        // An empty question is not an ask.
        assert!(parse("<ask to=\"Ada\">  </ask>").asks.is_empty());
        // No closing tag: the brief runs to the end of the answer.
        let u = parse("Start <assign to=\"Ada\">brief without end");
        assert_eq!(u.assigns.len(), 1);
        assert_eq!(u.assigns[0].text, "brief without end");
        assert_eq!(u.visible, "Start");
        // Stray closing tags are hidden; a lone opening tag with no '>' hides the rest.
        assert_eq!(parse("a </assign> b </expected>").visible, "a  b");
        assert_eq!(parse("hi <assign to=\"X").visible, "hi");
        // Plain text with a '<' is left alone.
        assert_eq!(parse("a < b and c").visible, "a < b and c");
    }

    #[test]
    fn tasks_wait_in_order_and_one_per_member() {
        let members = vec![(11, "Worker 1".to_string()), (12, "Worker 2".to_string())];
        let (round, planned) = plan(&members, 10, &[assign("a", "Worker 1", &[]), assign("b", "worker 2", &["a"])], &[], 5).unwrap();
        assert_eq!(round, 1);
        assert_eq!(planned[1].to, 12);
        assert_eq!(planned[1].after, vec![0]);
        // Both start at once when free, b only after a completes.
        let mut tasks = vec![task(1, 11, TaskState::Queued, vec![]), task(2, 12, TaskState::Queued, vec![1])];
        assert_eq!(ready(&tasks, |_| true), vec![1]);
        tasks[0].state = TaskState::Completed;
        assert_eq!(ready(&tasks, |_| true), vec![2]);
        // A busy member is skipped.
        assert!(ready(&tasks, |m| m != 12).is_empty());
        // Two tasks for one member: only the first starts.
        let tasks2 = vec![task(3, 11, TaskState::Queued, vec![]), task(4, 11, TaskState::Queued, vec![])];
        assert_eq!(ready(&tasks2, |_| true), vec![3]);
    }

    #[test]
    fn unknown_members_labels_and_loops_are_refused() {
        let members = vec![(11, "Worker 1".to_string())];
        assert!(plan(&members, 10, &[assign("a", "Nobody", &[])], &[], 5).unwrap_err().contains("No group member"));
        assert!(plan(&members, 10, &[assign("a", "Worker 1", &["zz"])], &[], 5).is_err());
        assert!(plan(&members, 10, &[assign("a", "Worker 1", &["b"]), assign("b", "Worker 1", &["a"])], &[], 5).unwrap_err().contains("loop"));
        assert!(plan(&members, 11, &[assign("a", "Worker 1", &[])], &[], 5).unwrap_err().contains("itself"));
    }

    #[test]
    fn a_failed_or_stopped_task_blocks_its_dependants() {
        let tasks = vec![task(1, 11, TaskState::Stopped, vec![]), task(2, 12, TaskState::Queued, vec![1]), task(3, 13, TaskState::Queued, vec![9])];
        let b = blocked(&tasks);
        assert_eq!(b.len(), 2);
        assert!(b.iter().any(|(id, why)| *id == 2 && why.contains("stopped")));
        assert!(b.iter().any(|(id, _)| *id == 3));
        assert!(ready(&tasks, |_| true).is_empty());
    }

    #[test]
    fn the_assigner_is_woken_once_per_round() {
        let mut tasks = vec![task(1, 11, TaskState::Completed, vec![]), task(2, 12, TaskState::Working, vec![])];
        // Ending the first task does not wake the lead while the second runs.
        assert_eq!(round_done(&mut tasks, 1), None);
        tasks[1].state = TaskState::Completed;
        assert_eq!(round_done(&mut tasks, 2), Some(vec![1, 2]));
        // Ending again (or ending another task of the round) does not wake it a second time.
        assert_eq!(round_done(&mut tasks, 2), None);
        assert_eq!(round_done(&mut tasks, 1), None);
        // A new round for the same request is a new wake.
        let mut next = task(3, 11, TaskState::Completed, vec![]);
        next.round = 2;
        tasks.push(next);
        assert_eq!(round_done(&mut tasks, 3), Some(vec![3]));
    }

    #[test]
    fn rounds_and_task_counts_are_capped() {
        let members = vec![(11, "Worker 1".to_string())];
        let rounds: Vec<Task> = (1..=3).map(|r| {
            let mut t = task(r as u64, 11, TaskState::Completed, vec![]);
            t.round = r;
            t
        }).collect();
        // A fourth round is refused.
        assert!(plan(&members, 10, &[assign("a", "Worker 1", &[])], &rounds, 5).unwrap_err().contains("rounds"));
        // Ten tasks in all is the most for one request.
        let many: Vec<Task> = (1..=9).map(|i| task(100 + i, 11, TaskState::Completed, vec![])).collect();
        assert!(plan(&members, 10, &[assign("a", "Worker 1", &[]), assign("b", "Worker 1", &[])], &many, 5).unwrap_err().contains("at most"));
        assert!(plan(&members, 10, &[assign("a", "Worker 1", &[])], &many, 5).is_ok());
    }

    #[test]
    fn old_canvases_have_no_tasks() {
        let doc: crate::model::Doc = serde_json::from_str(r#"{"nodes":[],"projects":[],"camera":null,"next_id":4}"#).expect("an old canvas loads");
        assert!(doc.tasks.is_empty());
        assert!(doc.superseded.is_empty());
    }

    #[test]
    fn the_wake_prompt_lists_each_result() {
        let p = wake_prompt(&[("Worker 1".into(), TaskState::Completed, "Mango".into()), ("Worker 2".into(), TaskState::Failed, String::new())], true);
        assert!(p.contains("- Worker 1 (completed): Mango"));
        assert!(p.contains("- Worker 2 (failed): (no result)"));
        assert!(p.contains("another round"));
        assert!(wake_prompt(&[], false).contains("No more tasks"));
    }
}
