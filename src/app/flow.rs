// Tasks in a group, like an OpenBot channel: an answer's assignments become tasks, members run them in
// parallel, and the lead is woken with the results. tasks.rs holds the rules (and their tests); this file
// is the app's side: what a finished answer does, and starting, ending, stopping and retrying tasks.
use super::{DriftApp, Hand};
use crate::model::{now_secs, Group, Message, Role, RunState};
use crate::talk;
use crate::tasks::{self, Task, TaskState};
use egui::Context;

/// A finished answer, as the flow needs it: its shared number, its visible text, and what its tags asked.
pub(super) struct Answered {
    pub node: u64,
    pub mid: u64,
    pub text: String,
    pub parsed: tasks::Parsed,
}

impl DriftApp {
    fn title_of(&self, id: u64) -> String {
        self.doc.node(id).map(|n| n.title.clone()).unwrap_or_default()
    }

    /// A new shared number (messages and task cards share one count).
    fn next_num(&mut self) -> u64 {
        let n = self.doc.next_id;
        self.doc.next_id += 1;
        n
    }

    /// The agent group `node` is in, if any: assignments and <ask> tags work inside one.
    fn agent_group_of(&self, node: u64) -> Option<Group> {
        self.doc.groups.iter().find(|g| g.members.contains(&node)).cloned()
    }

    /// A short note in a chat (not shared): why something was not done.
    fn notice(&mut self, node: u64, text: &str) {
        if let Some(n) = self.doc.node_mut(node) {
            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: text.to_string() });
        }
    }

    /// Everything a finished answer does: its assignments become tasks, its questions go out, the task it was
    /// doing ends (unless it waits for answers or for its own tasks), and an answer to a question goes back
    /// to the one who asked.
    pub(super) fn answer_done(&mut self, a: Answered, ctx: &Context) {
        let node = a.node;
        let tid = self.doc.node(node).map(|n| n.task).unwrap_or(0);
        let root = self.doc.node(node).map(|n| n.root).unwrap_or(0);
        let asker = talk::take_asker(&mut self.dm_asks, node);
        let group = self.agent_group_of(node);
        // 1. Assignments: checked as a whole, then made as queued tasks.
        let mut made = false;
        if !a.parsed.assigns.is_empty() {
            match &group {
                None => self.notice(node, "Only a member of a group can give out tasks, so these were not made."),
                Some(g) => {
                    let members: Vec<(u64, String)> = g.members.iter().filter_map(|m| self.doc.node(*m).map(|n| (*m, n.title.clone()))).collect();
                    match tasks::plan(&members, node, &a.parsed.assigns, &self.doc.tasks, root) {
                        Ok((round, planned)) => {
                            let now = now_secs();
                            let ids: Vec<u64> = planned.iter().map(|_| self.next_num()).collect();
                            let cards: Vec<u64> = planned.iter().map(|_| self.next_num()).collect();
                            for (i, p) in planned.iter().enumerate() {
                                self.doc.tasks.push(Task {
                                    id: ids[i],
                                    group: g.id,
                                    from: node,
                                    to: p.to,
                                    text: p.text.clone(),
                                    expected: p.expected.clone(),
                                    after: p.after.iter().map(|j| ids[*j]).collect(),
                                    state: TaskState::Queued,
                                    result: String::new(),
                                    result_mid: 0,
                                    root,
                                    round,
                                    from_mid: a.mid,
                                    mid: cards[i],
                                    created: now,
                                    ended: 0.0,
                                    woken: false,
                                });
                            }
                            made = true;
                        }
                        Err(why) => self.notice(node, &why),
                    }
                }
            }
        }
        // 2. Questions: each <ask> tag is a new message to its member; a leading @name in the answer asks that
        // member about the answer itself.
        let mut asked: Vec<(u64, u64, String)> = vec![];
        for q in &a.parsed.asks {
            let to = group.as_ref().and_then(|g| g.members.iter().find(|m| self.title_of(**m).trim().eq_ignore_ascii_case(q.to.trim())).copied());
            match to {
                Some(to) => {
                    let mid = self.post_question(node, to, &q.text);
                    asked.push((to, mid, q.text.clone()));
                }
                None => self.notice(node, &format!("No group member is called {}, so the question was not sent.", q.to)),
            }
        }
        // The one who asked gets this answer back below (5), so naming it doesn't send it a second time.
        for to in talk::route_answer(&self.doc, node, &a.text).into_iter().filter(|to| Some(*to) != asker) {
            asked.push((to, a.mid, a.text.clone()));
        }
        let had_asks = !asked.is_empty();
        for (to, mid, text) in asked {
            self.ask_member(node, to, mid, &text, ctx);
        }
        // 3. The task it was doing ends with this answer, unless the answer waits for questions or its own tasks.
        let waiting = made || had_asks || self.doc.tasks.iter().any(|t| t.from == node && !t.state.ended());
        if tid != 0 && !waiting {
            if let Some(n) = self.doc.node_mut(node) {
                n.task = 0;
            }
            let result = if a.text.trim().is_empty() { "(no written answer)".to_string() } else { a.text.clone() };
            self.end_task(tid, TaskState::Completed, result, a.mid, ctx);
        }
        // 4. The lead's final answer after a round replaces the messages it wrote while assigning.
        if !waiting {
            let earlier: Vec<u64> = self.doc.tasks.iter().filter(|t| t.from == node && t.root == root && t.woken).map(|t| t.from_mid).collect();
            for m in earlier {
                if !self.doc.superseded.contains(&m) {
                    self.doc.superseded.push(m);
                }
            }
        }
        // 5. Who asked this answer gets it back, once. Otherwise a name outside the group is a direct message.
        match asker {
            Some(asker) => self.return_answer(asker, node, a.mid, &a.text, ctx),
            None => {
                for to in talk::route_direct(&self.doc, node, &a.text) {
                    self.send_direct(node, to, &a.text, ctx);
                }
            }
        }
        self.start_ready(ctx);
        self.dirty = true;
    }

    /// A question from a member to another member of its group: a message in the other's chat, shown in the
    /// group's shared chat from the one who asked. Returns its number.
    fn post_question(&mut self, from: u64, to: u64, text: &str) -> u64 {
        let mid = self.next_num();
        let key = talk::group_key(&self.doc, to);
        let sender = self.title_of(from);
        if let Some(n) = self.doc.node_mut(to) {
            n.messages.push(Message { group: key, mid, from: Some(sender), role: Role::User, text: text.to_string() });
            n.last_at = now_secs();
        }
        mid
    }

    /// `from` asks `to` about shared message `mid`: `to` answers once, and the answer goes back to `from`
    /// (see return_answer). Past the hand-off limit, the chain pauses.
    fn ask_member(&mut self, from: u64, to: u64, mid: u64, text: &str, ctx: &Context) {
        let hops = self.doc.node(from).map(|n| n.hops).unwrap_or(0) + 1;
        if !talk::hand_off_allowed(hops, self.doc.settings.max_turns) {
            self.pause_here(from, ctx);
            return;
        }
        // The message shows in the receiving card too ("via" the sender), not only in the sender's.
        let sender = self.title_of(from);
        self.copy_shared(to, mid, &sender, text);
        self.dm_asks.push((to, from));
        self.deliver(to, from, mid, text, hops, false, ctx);
    }

    /// Puts shared message `mid` (written by the member called `sender`) into card `to` as a message to it,
    /// unless that card already holds it. The shared chat counts each number once, so the copy never doubles.
    pub(super) fn copy_shared(&mut self, to: u64, mid: u64, sender: &str, text: &str) {
        let key = talk::group_key(&self.doc, to);
        let Some(n) = self.doc.node_mut(to) else { return };
        if mid != 0 && n.messages.iter().any(|m| m.mid == mid) {
            return;
        }
        n.messages.push(Message { group: key, mid, from: Some(sender.to_string()), role: Role::User, text: text.to_string() });
        n.last_at = now_secs();
    }

    /// An asked member could not answer (it failed or was stopped): the one who asked is told, and carries on.
    pub(super) fn asker_gets_failure(&mut self, node: u64, asker: u64, why: &str, ctx: &Context) {
        let name = self.title_of(node);
        self.notice(asker, &format!("{name} could not answer your message."));
        let hops = self.doc.node(asker).map(|n| n.hops).unwrap_or(0) + 1;
        let mid = self.next_num();
        let prompt = format!("{name} could not answer your message ({why}). Carry on for the user from here.");
        self.ask_direct(asker, node, mid, why, hops, prompt, ctx);
    }

    /// A member's run failed: a task it was doing fails with the error (and its dependants with it).
    pub(super) fn answer_failed(&mut self, node: u64, error: &str, ctx: &Context) {
        let tid = self.doc.node(node).map(|n| n.task).unwrap_or(0);
        if tid == 0 {
            return;
        }
        if let Some(n) = self.doc.node_mut(node) {
            n.task = 0;
        }
        let why: String = error.lines().next().unwrap_or("").chars().take(300).collect();
        self.end_task(tid, TaskState::Failed, why, 0, ctx);
    }

    /// Starts a task: its member is asked for it now, with the assigner's brief and the shared chat.
    pub(super) fn start_task(&mut self, tid: u64, ctx: &Context) {
        let Some(t) = self.doc.tasks.iter().find(|t| t.id == tid).cloned() else { return };
        let assigner = self.title_of(t.from);
        let members: Vec<u64> = self.doc.groups.iter().find(|g| g.id == t.group).map(|g| g.members.clone()).unwrap_or_default();
        let shared: String = talk::transcript(&self.doc, &members, u64::MAX, talk::TRANSCRIPT_LAST).iter().map(|(who, said)| format!("{who}: {said}\n\n")).collect();
        let prompt = tasks::task_prompt(&assigner, &t.text, &t.expected, &shared);
        if let Some(x) = self.doc.tasks.iter_mut().find(|x| x.id == tid) {
            x.state = TaskState::Working;
        }
        if let Some(n) = self.doc.node_mut(t.to) {
            n.task = tid;
            n.root = t.root;
        }
        self.start(t.to, 0, prompt, 0, false, ctx);
    }

    /// Starts every queued task that may start: its members are free and the tasks it waits for are done.
    /// Tasks that can never start (a task they wait for failed or was stopped) fail first.
    pub(super) fn start_ready(&mut self, ctx: &Context) {
        // A task whose member was removed from the canvas can't be done: it fails (undo brings the card back, not the task).
        let gone: Vec<u64> = self.doc.tasks.iter().filter(|t| !t.state.ended() && self.doc.node(t.to).is_none()).map(|t| t.id).collect();
        for id in gone {
            self.end_task(id, TaskState::Failed, "The member was removed from the canvas.".into(), 0, ctx);
        }
        loop {
            let blocked = tasks::blocked(&self.doc.tasks);
            if !blocked.is_empty() {
                for (id, why) in blocked {
                    self.end_task(id, TaskState::Failed, why, 0, ctx);
                }
                continue;
            }
            // A member is busy while it answers, while it holds a task, or while it waits for an answer to a question.
            let mut busy: Vec<u64> = self.doc.nodes.iter().filter(|n| n.state == RunState::Working || n.task != 0).map(|n| n.id).collect();
            busy.extend(self.dm_asks.iter().map(|(_, asker)| *asker));
            let ready = tasks::ready(&self.doc.tasks, |m| !busy.contains(&m));
            if ready.is_empty() {
                break;
            }
            for id in ready {
                self.start_task(id, ctx);
            }
        }
    }

    /// Ends a task. Its member is free again (unless it is still answering). When the round it belongs to has
    /// all ended, the assigner is woken with the results. Then whatever may start, starts.
    pub(super) fn end_task(&mut self, tid: u64, state: TaskState, result: String, result_mid: u64, ctx: &Context) {
        let now = now_secs();
        let Some(t) = self.doc.tasks.iter_mut().find(|t| t.id == tid) else { return };
        if t.state.ended() {
            return;
        }
        t.state = state;
        t.result = result;
        t.result_mid = result_mid;
        t.ended = now;
        let to = t.to;
        if let Some(n) = self.doc.node_mut(to) {
            if n.task == tid && n.state != RunState::Working {
                n.task = 0;
            }
        }
        if let Some(ids) = tasks::round_done(&mut self.doc.tasks, tid) {
            self.wake_assigner(ids, ctx);
        }
        self.start_ready(ctx);
        self.dirty = true;
    }

    /// Wakes the assigner of a finished round with its results: its next turn (queued while it is busy).
    fn wake_assigner(&mut self, ids: Vec<u64>, ctx: &Context) {
        let ts: Vec<Task> = self.doc.tasks.iter().filter(|t| ids.contains(&t.id)).cloned().collect();
        let Some(first) = ts.first().cloned() else { return };
        let lead = first.from;
        if self.doc.node(lead).is_none() {
            return;
        }
        let results: Vec<(String, TaskState, String)> = ts.iter().map(|t| (self.title_of(t.to), t.state, t.result.clone())).collect();
        let known = self.doc.tasks.iter().filter(|t| t.root == first.root).count();
        let may_assign = first.round < tasks::MAX_ROUNDS && known < tasks::MAX_TASKS;
        let prompt = tasks::wake_prompt(&results, may_assign);
        if let Some(n) = self.doc.node_mut(lead) {
            n.root = first.root;
        }
        let busy = self.doc.node(lead).map(|n| n.state == RunState::Working).unwrap_or(false);
        if busy {
            self.relay_queue.push(Hand { to: lead, from: talk::YOU_ID, mid: 0, text: String::new(), hops: 0, prompt: Some(prompt) });
        } else {
            self.start(lead, 0, prompt, 0, false, ctx);
        }
    }

    /// Stops a task: it never resumes, its dependants fail. Its answer, if it is still coming, is dropped.
    pub(super) fn stop_task(&mut self, tid: u64, ctx: &Context) {
        self.end_task(tid, TaskState::Stopped, "Stopped by the user.".into(), 0, ctx);
    }

    /// Stops every task of a group that has not ended.
    pub(super) fn stop_group_tasks(&mut self, gid: u64, ctx: &Context) {
        let ids: Vec<u64> = self.doc.tasks.iter().filter(|t| t.group == gid && !t.state.ended()).map(|t| t.id).collect();
        for id in ids {
            self.stop_task(id, ctx);
        }
    }

    /// Runs a stopped (or interrupted) task again. Its round wakes its assigner again when it ends.
    pub(super) fn retry_task(&mut self, tid: u64, ctx: &Context) {
        let Some(t) = self.doc.tasks.iter().find(|t| t.id == tid).cloned() else { return };
        if t.state != TaskState::Stopped {
            return;
        }
        for x in self.doc.tasks.iter_mut().filter(|x| x.from == t.from && x.root == t.root && x.round == t.round) {
            x.woken = false;
        }
        if let Some(x) = self.doc.tasks.iter_mut().find(|x| x.id == tid) {
            x.state = TaskState::Queued;
            x.result.clear();
            x.result_mid = 0;
            x.ended = 0.0;
        }
        self.start_ready(ctx);
        self.dirty = true;
    }
}
