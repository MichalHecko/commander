//! Background tasks in the UI: starting them, the strip above the action bar, the detail popup.

use crate::{
    Workspace,
    fs::human_size,
    tasks::{self, Answer, Event, Op, Resolution, Status},
    theme::{Theme, u},
};
use gpui::{AnyElement, Context, Hsla, IntoElement, ParentElement, Styled, Window, div, prelude::*, relative, uniform_list};
use smol::channel::Sender;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

pub struct TaskView {
    pub id: u64,
    pub op: Op,
    pub title: String,
    pub bytes: u64,
    pub total_bytes: u64,
    pub items: u64,
    pub total_items: u64,
    pub current: String,
    pub conflicts: Vec<(usize, PathBuf, PathBuf)>,
    pub errors: Vec<(PathBuf, String)>,
    pub log: Vec<(PathBuf, Status)>,
    pub speed: Vec<f32>,
    sample: (Instant, u64),
    /// `Some(cancelled)` once the worker is done.
    pub finished: Option<bool>,
    pub answers: Sender<Answer>,
    pub cancel: Arc<AtomicBool>,
}

impl TaskView {
    pub fn new(id: u64, op: Op, title: String, answers: Sender<Answer>, cancel: Arc<AtomicBool>) -> Self {
        TaskView {
            id,
            op,
            title,
            bytes: 0,
            total_bytes: 0,
            items: 0,
            total_items: 0,
            current: String::new(),
            conflicts: Vec::new(),
            errors: Vec::new(),
            log: Vec::new(),
            speed: Vec::new(),
            sample: (Instant::now(), 0),
            finished: None,
            answers,
            cancel,
        }
    }

    pub fn fraction(&self) -> f32 {
        let f = if self.total_bytes > 0 {
            self.bytes as f32 / self.total_bytes as f32
        } else if self.total_items > 0 {
            self.items as f32 / self.total_items as f32
        } else {
            0.
        };
        if self.finished.is_some() { 1. } else { f.clamp(0., 1.) }
    }

    pub fn needs_attention(&self) -> bool {
        !self.conflicts.is_empty() || !self.errors.is_empty()
    }

    pub fn apply(&mut self, ev: Event) {
        match ev {
            Event::Progress { bytes, total_bytes, items, total_items, current } => {
                (self.bytes, self.total_bytes, self.items, self.total_items, self.current) =
                    (bytes, total_bytes, items, total_items, current);
                let dt = self.sample.0.elapsed().as_secs_f32();
                if dt >= 0.5 {
                    self.speed.push(bytes.saturating_sub(self.sample.1) as f32 / dt);
                    if self.speed.len() > 120 {
                        self.speed.remove(0);
                    }
                    self.sample = (Instant::now(), bytes);
                }
            }
            Event::Conflict { id, src, dst } => self.conflicts.push((id, src, dst)),
            Event::Item { path, status, msg } => {
                if let (Status::Failed, Some(m)) = (status, msg) {
                    self.errors.push((path.clone(), m));
                }
                self.log.push((path, status));
            }
            Event::Finished { cancelled } => self.finished = Some(cancelled),
        }
    }
}

impl Workspace {
    pub fn start_task(&mut self, op: Op, srcs: Vec<PathBuf>, dest: Option<PathBuf>, cx: &mut Context<Self>) {
        let title = match &dest {
            Some(d) => format!("{} → {}", crate::dialog::count(&srcs), d.display()),
            None => crate::dialog::count(&srcs),
        };
        let h = tasks::start(op, srcs, dest);
        let id = self.next_task;
        self.next_task += 1;
        self.tasks.push(TaskView::new(id, op, title, h.answers, h.cancel));
        for p in &mut self.panels {
            p.tab_mut().marked.clear();
        }
        let rx = h.events;
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let mut evs = vec![ev];
                while let Ok(e) = rx.try_recv() {
                    evs.push(e);
                }
                let done = evs.iter().any(|e| matches!(e, tasks::Event::Finished { .. }));
                let alive = this.update(cx, |ws, cx| {
                    if let Some(t) = ws.tasks.iter_mut().find(|t| t.id == id) {
                        evs.into_iter().for_each(|e| t.apply(e));
                    }
                    if done {
                        ws.load(0, cx);
                        ws.load(1, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() || done {
                    break;
                }
            }
            // clean finishes leave the strip on their own; problems stay until dismissed
            cx.background_executor().timer(Duration::from_secs(3)).await;
            this.update(cx, |ws, cx| {
                ws.tasks.retain(|t| t.id != id || t.needs_attention() || ws.task_detail.is_some_and(|d| d.0 == id));
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn open_task(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.tasks.iter().find(|t| t.id == id).is_some_and(|t| !t.needs_attention());
        self.task_detail = Some((id, all));
        window.focus(&self.detail_focus);
        cx.notify();
    }

    /// Closing the detail also drops tasks that finished cleanly while it was open.
    pub fn close_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.task_detail = None;
        self.tasks.retain(|t| t.finished.is_none() || t.needs_attention());
        self.focus_active(window, cx);
    }

    pub fn cancel_task(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter().find(|t| t.id == id) {
            t.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        cx.notify();
    }

    pub fn close_task(&mut self, id: u64, cx: &mut Context<Self>) {
        self.cancel_task(id, cx);
        self.tasks.retain(|t| t.id != id);
        if self.task_detail.is_some_and(|d| d.0 == id) {
            self.task_detail = None;
        }
    }

    pub fn answer(&mut self, id: u64, cid: usize, res: Resolution, all: bool, cx: &mut Context<Self>) {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) else { return };
        let _ = t.answers.send_blocking(Answer { id: cid, res, all });
        t.conflicts.retain(|c| !all && c.0 != cid);
        cx.notify();
    }
}

pub fn op_name(op: Op) -> &'static str {
    match op {
        Op::Copy => "Copy",
        Op::Move => "Move",
        Op::Trash => "Trash",
        Op::Delete => "Delete",
    }
}

fn op_color(op: Op, t: &Theme) -> Hsla {
    match op {
        Op::Copy => t.text_accent,
        Op::Move => t.image,
        Op::Trash => t.warning,
        Op::Delete => t.danger,
    }
}

fn button(id: impl Into<gpui::ElementId>, label: &'static str, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .py(u(2.))
        .rounded(u(t.radius))
        .border_1()
        .border_color(t.surface_line)
        .bg(t.surface_mid)
        .cursor_pointer()
        .hover(|s| s.bg(t.surface_high))
        .child(label)
}

pub fn strip(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if ws.tasks.is_empty() {
        return None;
    }
    let t = cx.global::<Theme>().clone();
    Some(
        div()
            .id("task-strip")
            .flex()
            .gap_2()
            .p_2()
            .bg(t.surface_mid)
            .border_t_1()
            .border_color(t.surface_line)
            .overflow_x_scroll()
            .children(ws.tasks.iter().map(|task| {
                let id = task.id;
                let color = op_color(task.op, &t);
                let pct = (task.fraction() * 100.).round();
                let state = match task.finished {
                    Some(true) => "Cancelled".to_string(),
                    Some(false) if task.needs_attention() => "Done with problems".into(),
                    Some(false) => "Done".into(),
                    None => format!("{pct}%"),
                };
                div()
                    .id(("task", id as usize))
                    .flex()
                    .flex_col()
                    .w(u(280.))
                    .flex_shrink_0()
                    .rounded(u(t.radius))
                    .bg(t.surface_low)
                    .border_1()
                    .border_color(t.surface_line)
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(move |ws, _, window, cx| ws.open_task(id, window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .h(u(30.))
                            .child(
                                div()
                                    .px_1()
                                    .rounded(u(t.radius))
                                    .bg(color)
                                    .text_color(gpui::white())
                                    .text_size(u(11.))
                                    .child(op_name(task.op)),
                            )
                            .child(div().text_size(u(12.)).child(state))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(u(12.))
                                    .text_color(t.text_secondary)
                                    .child(task.current.clone()),
                            )
                            .when(task.needs_attention(), |d| {
                                d.child(
                                    div()
                                        .text_size(u(12.))
                                        .text_color(t.warning)
                                        .child(format!("{} to resolve", task.conflicts.len() + task.errors.len())),
                                )
                            })
                            .child(
                                div()
                                    .id(("task-x", id as usize))
                                    .px_1()
                                    .rounded(u(t.radius))
                                    .hover(|s| s.bg(t.surface_high))
                                    .child(gpui::svg().path("icons/x.svg").size(u(12.)).text_color(t.text_secondary))
                                    .on_click(cx.listener(move |ws, _, _, cx| {
                                        cx.stop_propagation();
                                        ws.close_task(id, cx);
                                    })),
                            ),
                    )
                    .child(div().h(u(3.)).bg(t.surface_line).child(div().h_full().w(relative(task.fraction())).bg(color)))
            }))
            .into_any_element(),
    )
}

pub fn detail(ws: &Workspace, id: u64, all: bool, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let task = ws.tasks.iter().find(|t| t.id == id)?;
    let t = cx.global::<Theme>().clone();
    let color = op_color(task.op, &t);
    let max = task.speed.iter().copied().fold(1., f32::max);
    let speed_now = task.speed.last().copied().unwrap_or(0.);
    let graph = div()
        .flex()
        .items_end()
        .gap(u(1.))
        .h(u(64.))
        .p_1()
        .rounded(u(t.radius))
        .bg(t.surface_low)
        .children(task.speed.iter().map(|&s| div().w(u(3.)).h(relative(s / max)).bg(color)));
    let tab = |label: String, on: bool, all: bool| {
        div()
            .id(if all { "t-all" } else { "t-att" })
            .px_3()
            .py_1()
            .cursor_pointer()
            .border_b_2()
            .border_color(if on { color } else { gpui::transparent_black() })
            .child(label)
            .on_click(cx.listener(move |ws, _, _, cx| {
                if let Some(d) = ws.task_detail.as_mut() {
                    d.1 = all;
                }
                cx.notify();
            }))
    };
    let answer = |cid: usize, res: Resolution, all: bool, label: &'static str| {
        button((label, cid), label, &t)
            .on_click(cx.listener(move |ws, _, _, cx| ws.answer(id, cid, res, all, cx)))
    };
    let attention_rows = task.conflicts.len() + task.errors.len();
    let list = if all {
        uniform_list(
            "task-all",
            task.log.len(),
            cx.processor(move |ws: &mut Workspace, range: std::ops::Range<usize>, _, cx| {
                let t = cx.global::<Theme>().clone();
                let Some(task) = ws.tasks.iter().find(|t| t.id == id) else { return vec![] };
                range
                    .map(|i| {
                        let (p, s) = &task.log[i];
                        let (mark, c) = match s {
                            Status::Done => ("✓", t.success),
                            Status::Skipped => ("–", t.text_secondary),
                            Status::Failed => ("✗", t.danger),
                        };
                        div()
                            .flex()
                            .gap_2()
                            .h(u(22.))
                            .items_center()
                            .child(div().w(u(16.)).text_color(c).child(mark))
                            .child(div().truncate().child(p.display().to_string()))
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .flex_1()
        .into_any_element()
    } else {
        div()
            .id("attention")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .when(!task.conflicts.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pb_1()
                        .text_color(t.text_secondary)
                        .child(format!("{} already exist. For all:", task.conflicts.len()))
                        .child(answer(0, Resolution::Overwrite, true, "Overwrite all"))
                        .child(answer(0, Resolution::KeepBoth, true, "Keep both all"))
                        .child(answer(0, Resolution::Skip, true, "Skip all")),
                )
            })
            .children(task.conflicts.iter().map(|(cid, _src, dst)| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(t.warning).child("exists"))
                    .child(div().flex_1().min_w_0().truncate().child(dst.display().to_string()))
                    .child(answer(*cid, Resolution::Overwrite, false, "Overwrite"))
                    .child(answer(*cid, Resolution::KeepBoth, false, "Keep both"))
                    .child(answer(*cid, Resolution::Skip, false, "Skip"))
            }))
            .children(task.errors.iter().map(|(p, e)| {
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_color(t.danger).child("error"))
                    .child(div().flex_1().min_w_0().truncate().child(p.display().to_string()))
                    .child(div().text_color(t.text_secondary).child(e.clone()))
            }))
            .when(attention_rows == 0, |d| d.child(div().text_color(t.text_secondary).child("Nothing needs attention.")))
            .into_any_element()
    };
    Some(
        div()
            .w(u(760.))
            .h(u(480.))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(u(t.radius * 2.))
            .bg(t.surface_mid)
            .border_1()
            .border_color(t.surface_line)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().px_1().rounded(u(t.radius)).bg(color).text_color(gpui::white()).child(op_name(task.op)))
                    .child(div().flex_1().truncate().child(task.title.clone()))
                    .when(task.finished.is_none(), |d| {
                        d.child(button("cancel-task", "Cancel task", &t).on_click(cx.listener(move |ws, _, _, cx| {
                            ws.cancel_task(id, cx);
                        })))
                    })
                    .child(button("close-detail", "Close", &t).on_click(cx.listener(|ws, _, window, cx| ws.close_detail(window, cx)))),
            )
            .child(graph)
            .child(div().text_color(t.text_secondary).text_size(u(12.)).child(format!(
                "{}/s · {} of {} · {} of {} items · {}",
                human_size(speed_now as u64),
                human_size(task.bytes),
                human_size(task.total_bytes),
                task.items,
                task.total_items,
                task.current
            )))
            .child(
                div()
                    .flex()
                    .border_b_1()
                    .border_color(t.surface_line)
                    .child(tab(format!("Needs attention ({attention_rows})"), !all, false))
                    .child(tab(format!("All items ({})", task.log.len()), all, true)),
            )
            .child(list)
            .into_any_element(),
    )
}
