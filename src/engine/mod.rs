//! The Loop-Aware Task Manager, ported from the original's
//! `protobot/tasks/loop_tasks.py`. It is the source of truth for every plan
//! and for the intake (intake.rs): tasks (exercises), each either simple (one
//! status) or looped (a grid of iterations, the sets or rounds, by steps, the
//! movements of a circuit), every cell to do, done or skipped.
//!
//! Selectors `12`, `12.i2`, `12.s1`, `12.i2.s1`; commands `ls`, `add`, `sub`,
//! `done`, `skip`, `undo`, `remove`, parsed from the same command lines the
//! model writes (shell quoting and the original's flags); the three `ls`
//! listings and the markdown form, character for character.
//!
//! Sticky rules as the original: a task- or step-level mark touches only
//! iterations that are not fully done; skipped is not sticky; a step added to
//! a circuit is done in finished rounds; a round inserted between finished
//! ones is done.
//!
//! Defects fixed on purpose (plan 3.1): every error is returned (the original
//! printed it to stderr and the model saw an empty success); `add --after 0`
//! inserts at the start; marking an iteration or step that does not exist is
//! an error. The wrappers (tools.rs) fix the other two: a plain listing is not
//! printed twice, and a failed create leaves nothing behind.
pub mod intake;
pub mod names;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cell {
    Todo,
    Done,
    Skipped,
}

impl Cell {
    /// The enum value the original printed: "todo", "done", "skipped".
    pub fn word(self) -> &'static str {
        match self {
            Cell::Todo => "todo",
            Cell::Done => "done",
            Cell::Skipped => "skipped",
        }
    }
    fn char(self) -> char {
        match self {
            Cell::Todo => 't',
            Cell::Done => 'd',
            Cell::Skipped => 's',
        }
    }
    fn from_char(c: char) -> Option<Cell> {
        match c {
            't' => Some(Cell::Todo),
            'd' => Some(Cell::Done),
            's' => Some(Cell::Skipped),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: u32,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridCell {
    pub iteration: u32,
    pub step_id: u32,
    pub status: Cell,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: u32,
    pub title: String,
    pub steps: Vec<Step>,
    /// None: a simple task. Some(0) behaves as simple too (`--loop 0`).
    pub repeat_count: Option<u32>,
    pub grid: Vec<GridCell>,
    /// For simple tasks only; a looped task's own status stays todo.
    pub status: Cell,
}

impl Task {
    pub fn is_looped(&self) -> bool {
        matches!(self.repeat_count, Some(n) if n > 0)
    }
    pub fn rounds(&self) -> u32 {
        self.repeat_count.unwrap_or(0)
    }
    pub fn cell(&self, iteration: u32, step_id: u32) -> Option<&GridCell> {
        self.grid.iter().find(|c| c.iteration == iteration && c.step_id == step_id)
    }
    fn cell_mut(&mut self, iteration: u32, step_id: u32) -> Option<&mut GridCell> {
        self.grid.iter_mut().find(|c| c.iteration == iteration && c.step_id == step_id)
    }
    pub fn step(&self, id: u32) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }
    /// Every cell of the iteration is done (skipped does not count): sticky.
    pub fn is_iteration_complete(&self, iteration: u32) -> bool {
        if !self.is_looped() {
            return false;
        }
        let mut cells = self.grid.iter().filter(|c| c.iteration == iteration).peekable();
        cells.peek().is_some() && cells.all(|c| c.status == Cell::Done)
    }
    pub fn is_iteration_skipped(&self, iteration: u32) -> bool {
        if !self.is_looped() {
            return false;
        }
        let mut cells = self.grid.iter().filter(|c| c.iteration == iteration).peekable();
        cells.peek().is_some() && cells.all(|c| c.status == Cell::Skipped)
    }
    /// `[■■·⦸]`: done, skipped, anything else.
    pub fn progress(&self) -> String {
        if !self.is_looped() {
            return String::new();
        }
        let mut s = String::from("[");
        for i in 1..=self.rounds() {
            s.push(if self.is_iteration_complete(i) {
                '■'
            } else if self.is_iteration_skipped(i) {
                '⦸'
            } else {
                '·'
            });
        }
        s.push(']');
        s
    }
    /// Nothing left to do: every cell (or the simple status) is done or skipped.
    pub fn resolved(&self) -> bool {
        if self.is_looped() {
            self.grid.iter().all(|c| c.status != Cell::Todo)
        } else {
            self.status != Cell::Todo
        }
    }
    /// The first open cell in display order: (iteration, step id).
    pub fn first_todo(&self) -> Option<(u32, u32)> {
        for i in 1..=self.rounds() {
            for s in &self.steps {
                if self.cell(i, s.id).is_some_and(|c| c.status == Cell::Todo) {
                    return Some((i, s.id));
                }
            }
        }
        None
    }
}

/// One plan or one intake: the engine's whole state.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub next_id: u32,
    /// By id; listings are in id order.
    pub tasks: BTreeMap<u32, Task>,
}

impl Default for Board {
    fn default() -> Self {
        Board { next_id: 1, tasks: BTreeMap::new() }
    }
}

/// A parsed selector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selector {
    pub task: i64,
    pub iteration: Option<i64>,
    pub step: Option<i64>,
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.task)?;
        if let Some(i) = self.iteration {
            write!(f, ".i{i}")?;
        }
        if let Some(s) = self.step {
            write!(f, ".s{s}")?;
        }
        Ok(())
    }
}

/// Python's `int()` on a string: surrounding space, a sign, digits (and `_`
/// between digits).
pub fn py_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
        return None;
    }
    if !digits.chars().all(|c| c.is_ascii_digit() || c == '_') {
        return None;
    }
    let n: i64 = digits.replace('_', "").parse().ok()?;
    Some(if neg { -n } else { n })
}

impl Selector {
    pub fn parse(s: &str) -> Result<Selector, String> {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() > 3 {
            return Err(format!("Invalid selector: {s}"));
        }
        let task = py_int(parts[0]).ok_or_else(|| format!("Invalid task ID in selector: {}", parts[0]))?;
        let (mut iteration, mut step) = (None, None);
        for part in &parts[1..] {
            if let Some(rest) = part.strip_prefix('i') {
                if iteration.is_some() {
                    return Err(format!("Duplicate iteration in selector: {s}"));
                }
                iteration = Some(py_int(rest).ok_or_else(|| format!("Invalid iteration in selector: {part}"))?);
            } else if let Some(rest) = part.strip_prefix('s') {
                if step.is_some() {
                    return Err(format!("Duplicate step in selector: {s}"));
                }
                step = Some(py_int(rest).ok_or_else(|| format!("Invalid step in selector: {part}"))?);
            } else {
                return Err(format!("Invalid selector part: {part}"));
            }
        }
        Ok(Selector { task, iteration, step })
    }
}

/// Split a command line as Python's `shlex.split` does (POSIX quoting).
pub fn shlex(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            '\'' => {
                have = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => cur.push(c),
                        None => return Err("No closing quotation".into()),
                    }
                }
            }
            '"' => {
                have = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.peek().copied() {
                            Some(n @ ('\\' | '"' | '$' | '`' | '\n')) => {
                                chars.next();
                                if n != '\n' {
                                    cur.push(n);
                                }
                            }
                            _ => cur.push('\\'),
                        },
                        Some(c) => cur.push(c),
                        None => return Err("No closing quotation".into()),
                    }
                }
            }
            '\\' => {
                have = true;
                match chars.next() {
                    Some('\n') => {}
                    Some(n) => cur.push(n),
                    None => return Err("No escaped character".into()),
                }
            }
            c => {
                have = true;
                cur.push(c);
            }
        }
    }
    if have {
        out.push(cur);
    }
    Ok(out)
}

/// What `ls` shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    Full,
    Compact,
    Context(i64),
}

/// One command, parsed.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Ls { compact: bool, context: Option<i64> },
    Add { title: Option<String>, steps: Option<Vec<String>>, repeat: Option<i64>, after: Option<String> },
    Sub { selector: String, title: String },
    Mark { selector: String, status: Cell },
    Remove { selector: String },
}

const WORDS: &str = "ls, add, sub, done, skip, undo, remove";

/// Parse one command line (the original used argparse; its usage errors are
/// given here as words the model can act on).
pub fn parse(line: &str) -> Result<Command, String> {
    let args = shlex(line)?;
    let Some((word, rest)) = args.split_first() else {
        return Err(format!("empty command (use one of {WORDS})"));
    };
    // `--flag=value` is the same as `--flag value`.
    let mut v: Vec<String> = Vec::new();
    for a in rest {
        match a.split_once('=') {
            Some((k, val)) if k.starts_with("--") => {
                v.push(k.into());
                v.push(val.into());
            }
            _ => v.push(a.clone()),
        }
    }
    let flag = |a: &str| a.starts_with("--") || (a.starts_with('-') && a.len() > 1 && py_int(a).is_none());
    match word.as_str() {
        "ls" => {
            let (mut compact, mut context) = (false, None);
            let mut i = 0;
            while i < v.len() {
                match v[i].as_str() {
                    "--compact" => compact = true,
                    "--context" => {
                        let n = v.get(i + 1).ok_or("ls: --context needs a number (ls --context 5)")?;
                        context = Some(py_int(n).ok_or_else(|| format!("ls: --context needs a number, not '{n}'"))?);
                        i += 1;
                    }
                    other => return Err(format!("ls: unrecognized argument '{other}' (use ls, ls --compact or ls --context N)")),
                }
                i += 1;
            }
            Ok(Command::Ls { compact, context })
        }
        "add" => {
            let (mut title, mut steps, mut repeat, mut after) = (None, None::<Vec<String>>, None, None);
            let mut i = 0;
            while i < v.len() {
                match v[i].as_str() {
                    "--steps" => {
                        let mut s = Vec::new();
                        while i + 1 < v.len() && !flag(&v[i + 1]) {
                            s.push(v[i + 1].clone());
                            i += 1;
                        }
                        if s.is_empty() {
                            return Err("add: --steps needs at least one step name".into());
                        }
                        steps = Some(s);
                    }
                    "--loop" => {
                        let n = v.get(i + 1).ok_or("add: --loop needs a number")?;
                        repeat = Some(py_int(n).ok_or_else(|| format!("add: --loop needs a number, not '{n}'"))?);
                        i += 1;
                    }
                    "--after" => {
                        after = Some(v.get(i + 1).ok_or("add: --after needs a selector (a task id such as 3, 12.s1 or 12.i2)")?.clone());
                        i += 1;
                    }
                    a if flag(a) => return Err(format!("add: unrecognized argument '{a}'")),
                    a => {
                        if title.is_some() {
                            return Err(format!("add: unrecognized argument '{a}' (put the title in quotes)"));
                        }
                        title = Some(a.to_string());
                    }
                }
                i += 1;
            }
            Ok(Command::Add { title, steps, repeat, after })
        }
        "sub" => match v.as_slice() {
            [sel, title] => Ok(Command::Sub { selector: sel.clone(), title: title.clone() }),
            [] | [_] => Err("sub: needs a selector and a new title (sub 12 \"New Name\")".into()),
            _ => Err("sub: too many arguments (put the new title in quotes)".into()),
        },
        "done" | "skip" | "undo" | "remove" => match v.as_slice() {
            [sel] => Ok(if word == "remove" {
                Command::Remove { selector: sel.clone() }
            } else {
                let status = match word.as_str() {
                    "done" => Cell::Done,
                    "skip" => Cell::Skipped,
                    _ => Cell::Todo,
                };
                Command::Mark { selector: sel.clone(), status }
            }),
            [] => Err(format!("{word}: needs a selector (e.g. {word} 12.i2)")),
            _ => Err(format!("{word}: takes one selector")),
        },
        other => Err(format!("unknown command '{other}' (use one of {WORDS})")),
    }
}

/// Output as Python's `print` builds it: each write ends with a newline.
struct Out(String);

impl Out {
    fn w(&mut self, s: &str) {
        self.0.push_str(s);
        self.0.push('\n');
    }
    fn done(self) -> String {
        self.0.trim().to_string()
    }
}

impl Board {
    fn task(&self, id: i64) -> Result<&Task, String> {
        u32::try_from(id).ok().and_then(|i| self.tasks.get(&i)).ok_or_else(|| format!("Error: Task {id} not found."))
    }
    fn task_mut(&mut self, id: i64) -> Result<&mut Task, String> {
        u32::try_from(id).ok().and_then(|i| self.tasks.get_mut(&i)).ok_or_else(|| format!("Error: Task {id} not found."))
    }

    /// Run one command line. Ok is what the command printed (stripped);
    /// Err is its error, in the original's words where it had them.
    pub fn run(&mut self, line: &str) -> Result<String, String> {
        match parse(line)? {
            Command::Ls { compact, context } => match context {
                // --compact with --context: summary lines in the window.
                Some(n) => self.list_window(n, compact),
                None => self.list(if compact { View::Compact } else { View::Full }),
            },
            Command::Add { title, steps, repeat, after } => self.add(title, steps, repeat, after),
            Command::Sub { selector, title } => {
                let sel = Selector::parse(&selector).map_err(|e| format!("Error: {e}"))?;
                if let Some(step) = sel.step {
                    let task = self.task_mut(sel.task)?;
                    let id = task.id;
                    let st = u32::try_from(step)
                        .ok()
                        .and_then(|s| task.steps.iter_mut().find(|x| x.id == s))
                        .ok_or_else(|| format!("Error: Step {step} not found in task {id}."))?;
                    let old = std::mem::replace(&mut st.title, title.clone());
                    Ok(format!("Renamed step {sel}: '{old}' → '{title}'"))
                } else {
                    let task = self.task_mut(sel.task)?;
                    let old = std::mem::replace(&mut task.title, title.clone());
                    Ok(format!("Renamed task {}: '{old}' → '{title}'", sel.task))
                }
            }
            Command::Mark { selector, status } => {
                let sel = Selector::parse(&selector).map_err(|e| format!("Error: {e}"))?;
                self.mark(sel, status)
            }
            Command::Remove { selector } => {
                let sel = Selector::parse(&selector).map_err(|e| format!("Error: {e}"))?;
                self.remove(sel)
            }
        }
    }

    pub fn list(&self, view: View) -> Result<String, String> {
        match view {
            View::Context(n) => self.list_window(n, false),
            View::Full | View::Compact => {
                if self.tasks.is_empty() {
                    return Ok("No tasks.".into());
                }
                let mut out = Out(String::new());
                for t in self.tasks.values() {
                    if view == View::Compact || !t.is_looped() {
                        out.w(&summary(t));
                    } else {
                        expanded(&mut out, t);
                    }
                }
                Ok(out.done())
            }
        }
    }

    /// `ls --context N`: task N and its neighbours by position.
    fn list_window(&self, n: i64, compact: bool) -> Result<String, String> {
        if self.tasks.is_empty() {
            return Ok("No tasks.".into());
        }
        let ids: Vec<u32> = self.tasks.keys().copied().collect();
        let at = ids.iter().position(|&i| i as i64 == n).ok_or_else(|| format!("Error: Task {n} not found."))?;
        let (start, end) = (at.saturating_sub(1), (at + 1).min(ids.len() - 1));
        let mut out = Out(String::new());
        if start > 0 {
            out.w(&format!("... ({start} tasks hidden)\n"));
        }
        for id in &ids[start..=end] {
            let t = &self.tasks[id];
            if compact || !t.is_looped() {
                out.w(&summary(t));
            } else {
                expanded(&mut out, t);
            }
        }
        if end < ids.len() - 1 {
            out.w(&format!("\n... ({} tasks hidden)", ids.len() - end - 1));
        }
        Ok(out.done())
    }

    fn add(&mut self, title: Option<String>, steps: Option<Vec<String>>, repeat: Option<i64>, after: Option<String>) -> Result<String, String> {
        if let Some(a) = after.as_deref().filter(|a| a.contains('.')) {
            let sel = Selector::parse(a).map_err(|e| format!("Error: {e}"))?;
            if let (Some(it), None) = (sel.iteration, sel.step) {
                return self.add_iteration(sel.task, Some(it));
            }
            if let Some(step) = sel.step {
                let title = title.ok_or("Error: Title required when adding a step")?;
                return self.add_step(sel.task, &title, Some(step));
            }
            return Err("Error: --after must be a step selector (e.g., 12.s1), iteration selector (e.g., 12.i2), or task ID".into());
        }
        let title = title.ok_or("Error: Title required when adding a task")?;
        let after = match after {
            Some(a) => Some(py_int(&a).ok_or_else(|| format!("Error: invalid task id for --after: '{a}'"))?),
            None => None,
        };
        let repeat = match repeat {
            Some(n) if n < 0 => return Err(format!("Error: --loop must be 0 or more, not {n}")),
            Some(n) => Some(n.min(1000) as u32),
            None => None,
        };
        let id = self.add_task(&title, steps, repeat, after)?;
        Ok(format!("Added task {id}: {title}"))
    }

    /// `TaskStore.add_task`. `after` Some(0) inserts at the start (the fix).
    pub fn add_task(&mut self, title: &str, steps: Option<Vec<String>>, repeat: Option<u32>, after: Option<i64>) -> Result<u32, String> {
        let repeat = match (&steps, repeat) {
            (Some(s), None) if !s.is_empty() => Some(1),
            (_, r) => r,
        };
        let id = match after {
            Some(k) => {
                if k != 0 && !(k > 0 && self.tasks.contains_key(&(k as u32))) {
                    return Err(format!("Error: Task {k} not found"));
                }
                let k = k as u32;
                let old = std::mem::take(&mut self.tasks);
                let mut new = BTreeMap::new();
                for (tid, mut t) in old {
                    if tid <= k {
                        new.insert(tid, t);
                    } else {
                        t.id = tid + 1;
                        new.insert(tid + 1, t);
                    }
                }
                // The original's next_id (which skips one after an insert),
                // kept from colliding with the new task.
                let formula = new.keys().next_back().map_or(1, |m| m + 2);
                self.next_id = formula.max(k + 2);
                self.tasks = new;
                k + 1
            }
            None => {
                let id = self.next_id;
                self.next_id += 1;
                id
            }
        };
        let mut task_steps = Vec::new();
        if let Some(s) = steps.filter(|s| !s.is_empty()) {
            for (i, t) in s.into_iter().enumerate() {
                task_steps.push(Step { id: i as u32 + 1, title: t });
            }
        } else if repeat.is_some_and(|r| r > 0) {
            task_steps.push(Step { id: 1, title: title.to_string() });
        }
        let mut grid = Vec::new();
        for it in 1..=repeat.unwrap_or(0) {
            for s in &task_steps {
                grid.push(GridCell { iteration: it, step_id: s.id, status: Cell::Todo });
            }
        }
        self.tasks.insert(id, Task { id, title: title.to_string(), steps: task_steps, repeat_count: repeat, grid, status: Cell::Todo });
        Ok(id)
    }

    pub fn add_step(&mut self, task_id: i64, title: &str, after_step: Option<i64>) -> Result<String, String> {
        let task = self.task_mut(task_id)?;
        if !task.is_looped() {
            return Err(format!("Error: Task {task_id} is not looped."));
        }
        let new_id = task.steps.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let step = Step { id: new_id, title: title.to_string() };
        match after_step {
            Some(a) => {
                let pos = task.steps.iter().position(|s| s.id as i64 == a).ok_or_else(|| format!("Error: Step {a} not found."))?;
                task.steps.insert(pos + 1, step);
            }
            None => task.steps.push(step),
        }
        for it in 1..=task.rounds() {
            let status = if task.is_iteration_complete(it) { Cell::Done } else { Cell::Todo };
            task.grid.push(GridCell { iteration: it, step_id: new_id, status });
        }
        Ok(format!("Added step s{new_id} to task {task_id}: '{title}'"))
    }

    pub fn add_iteration(&mut self, task_id: i64, after: Option<i64>) -> Result<String, String> {
        let task = self.task_mut(task_id)?;
        if !task.is_looped() {
            return Err(format!("Error: Task {task_id} is not looped."));
        }
        let n = task.rounds();
        let pos = match after {
            Some(a) => {
                if a < 1 || a > n as i64 {
                    return Err(format!("Error: Iteration {a} out of range (1-{n})."));
                }
                for c in task.grid.iter_mut() {
                    if c.iteration as i64 > a {
                        c.iteration += 1;
                    }
                }
                a as u32
            }
            None => n,
        };
        task.repeat_count = Some(n + 1);
        let status = match after {
            Some(_) => {
                let prev = task.is_iteration_complete(pos);
                let next = if pos + 1 <= n + 1 { task.is_iteration_complete(pos + 2) } else { false };
                if prev && (pos + 2 > n + 1 || next) {
                    Cell::Done
                } else {
                    Cell::Todo
                }
            }
            None => Cell::Todo,
        };
        let ids: Vec<u32> = task.steps.iter().map(|s| s.id).collect();
        for s in ids {
            task.grid.push(GridCell { iteration: pos + 1, step_id: s, status });
        }
        Ok(format!("Added iteration i{} to task {task_id}", pos + 1))
    }

    /// `CommandHandler.mark`, cascading down, sticky for finished iterations.
    pub fn mark(&mut self, sel: Selector, status: Cell) -> Result<String, String> {
        let task = self.task_mut(sel.task)?;
        if !task.is_looped() {
            task.status = status;
            return Ok(format!("Marked {}: {sel}", status.word()));
        }
        let n = task.rounds();
        let check_it = |i: i64| -> Result<u32, String> {
            if i < 1 || i > n as i64 {
                Err(format!("Error: Iteration {i} out of range (1-{n})."))
            } else {
                Ok(i as u32)
            }
        };
        let tid = task.id;
        let check_step = |t: &Task, s: i64| -> Result<u32, String> {
            t.steps.iter().find(|x| x.id as i64 == s).map(|x| x.id).ok_or_else(|| format!("Error: Step {s} not found in task {tid}."))
        };
        match (sel.iteration, sel.step) {
            (None, None) => {
                for it in 1..=n {
                    if !task.is_iteration_complete(it) {
                        for c in task.grid.iter_mut().filter(|c| c.iteration == it) {
                            c.status = status;
                        }
                    }
                }
                Ok(format!("Marked {}: {sel} (open iterations only)", status.word()))
            }
            (Some(i), None) => {
                let i = check_it(i)?;
                for c in task.grid.iter_mut().filter(|c| c.iteration == i) {
                    c.status = status;
                }
                Ok(format!("Marked {}: {sel}", status.word()))
            }
            (None, Some(s)) => {
                let s = check_step(task, s)?;
                for it in 1..=n {
                    if !task.is_iteration_complete(it) {
                        if let Some(c) = task.cell_mut(it, s) {
                            c.status = status;
                        }
                    }
                }
                Ok(format!("Marked {}: {sel} (open iterations only)", status.word()))
            }
            (Some(i), Some(s)) => {
                let cell = u32::try_from(i).ok().zip(u32::try_from(s).ok()).and_then(|(i, s)| task.cell_mut(i, s));
                match cell {
                    Some(c) => {
                        c.status = status;
                        Ok(format!("Marked {}: {sel}", status.word()))
                    }
                    None => Err(format!("Error: Cell {sel} not found.")),
                }
            }
        }
    }

    pub fn remove(&mut self, sel: Selector) -> Result<String, String> {
        let task = self.task_mut(sel.task)?;
        if let Some(s) = sel.step {
            let pos = task.steps.iter().position(|x| x.id as i64 == s).ok_or_else(|| format!("Error: Step {s} not found."))?;
            let step = task.steps.remove(pos);
            task.grid.retain(|c| c.step_id != step.id);
            Ok(format!("Removed step {sel}: '{}'", step.title))
        } else if let Some(i) = sel.iteration {
            if !task.is_looped() {
                return Err(format!("Error: Task {} is not looped.", sel.task));
            }
            let n = task.rounds();
            if i < 1 || i > n as i64 {
                return Err(format!("Error: Iteration {i} out of range (1-{n})."));
            }
            let i = i as u32;
            task.grid.retain(|c| c.iteration != i);
            for c in task.grid.iter_mut() {
                if c.iteration > i {
                    c.iteration -= 1;
                }
            }
            task.repeat_count = Some(n - 1);
            Ok(format!("Removed iteration {sel}: i{i}"))
        } else {
            let t = self.tasks.remove(&(sel.task as u32)).expect("checked above");
            Ok(format!("Removed task {}: '{}'", sel.task, t.title))
        }
    }

    /// `format_workout_as_markdown`: the plan as the call's context shows it.
    pub fn markdown(&self) -> String {
        if self.tasks.is_empty() {
            return "No tasks in this workout.".into();
        }
        let mut lines: Vec<String> = Vec::new();
        for t in self.tasks.values() {
            lines.push(format!("## {}. {}", t.id, t.title));
            lines.push(String::new());
            if !t.is_looped() {
                let e = match t.status {
                    Cell::Done => "✅",
                    Cell::Skipped => "⏭️",
                    Cell::Todo => "⬜",
                };
                lines.push(format!("Status: {e} {}", t.status.word()));
                lines.push(String::new());
                continue;
            }
            lines.push(format!("**Loop:** {}× iterations", t.rounds()));
            lines.push(String::new());
            let mut header = vec!["Iteration".to_string()];
            header.extend(t.steps.iter().map(|s| format!("{}. {}", s.id, s.title)));
            lines.push(format!("| {} |", header.join(" | ")));
            lines.push(format!("| {} |", vec!["---"; header.len()].join(" | ")));
            for it in 1..=t.rounds() {
                let mut row = vec![format!("**{it}**")];
                for s in &t.steps {
                    row.push(
                        match t.cell(it, s.id).map(|c| c.status) {
                            Some(Cell::Done) => "✅",
                            Some(Cell::Skipped) => "⏭️",
                            Some(Cell::Todo) => "⬜",
                            None => "❓",
                        }
                        .to_string(),
                    );
                }
                lines.push(format!("| {} |", row.join(" | ")));
            }
            lines.push(String::new());
        }
        lines.join("\n")
    }

    /// Every task resolved (done or skipped), and at least one task.
    pub fn complete(&self) -> bool {
        !self.tasks.is_empty() && self.tasks.values().all(Task::resolved)
    }

    /// The first open cell in plan order: (task, iteration, step). A simple
    /// task gives iteration and step 0.
    pub fn next_todo(&self) -> Option<(u32, u32, u32)> {
        for t in self.tasks.values() {
            if t.is_looped() {
                if let Some((i, s)) = t.first_todo() {
                    return Some((t.id, i, s));
                }
            } else if t.status == Cell::Todo {
                return Some((t.id, 0, 0));
            }
        }
        None
    }

    /// The task that follows `id` in position.
    pub fn after(&self, id: u32) -> Option<&Task> {
        self.tasks.range(id + 1..).next().map(|(_, t)| t)
    }
}

/// `_print_task_summary`.
fn summary(t: &Task) -> String {
    let mut parts = vec![t.id.to_string(), t.title.clone()];
    if t.is_looped() {
        parts.push(format!("loop {}×", t.rounds()));
        parts.push(format!("steps[{}]", t.steps.iter().map(|s| s.title.as_str()).collect::<Vec<_>>().join(", ")));
        parts.push(format!("progress {}", t.progress()));
    } else {
        parts.push(format!(
            "[{}]",
            match t.status {
                Cell::Done => '✓',
                Cell::Skipped => '⦸',
                Cell::Todo => '·',
            }
        ));
    }
    parts.join("  ")
}

fn pad(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n >= w {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(w - n))
    }
}

/// `_print_expanded_task`.
fn expanded(out: &mut Out, t: &Task) {
    out.w(&format!("\n{}  {}", t.id, t.title));
    out.w(&format!("  Loop: {}× iterations", t.rounds()));
    out.w("");
    let widths: Vec<usize> = t.steps.iter().map(|s| 15.max(format!("s{}: {}", s.id, s.title).chars().count() + 2)).collect();
    let mut header = String::from("  Iter  |");
    for (s, w) in t.steps.iter().zip(&widths) {
        header += &format!(" {} |", pad(&format!("s{}: {}", s.id, s.title), *w));
    }
    out.w(&header);
    out.w(&format!("  {}", "-".repeat(header.chars().count() - 2)));
    for it in 1..=t.rounds() {
        let mut row = format!("   {} |", pad(&format!("i{it}"), 4));
        for (s, w) in t.steps.iter().zip(&widths) {
            let text = match t.cell(it, s.id).map(|c| c.status) {
                Some(Cell::Done) => "■ done",
                Some(Cell::Skipped) => "⦸ skipped",
                Some(Cell::Todo) => "· todo",
                None => "?",
            };
            row += &format!(" {} |", pad(text, *w));
        }
        out.w(&row);
    }
    out.w("");
}

// ---------------------------------------------------------------------------
// Stored form. Compact, because the emulator gives an app 512 KiB: a task is
// {id, t(itle), n (loop count, absent for simple), s(teps) [[id, title]]
// (absent for the implicit single step), g(rid): one string per iteration,
// a letter per step in display order (t/d/s, ? for a missing cell)}.

#[derive(Serialize, Deserialize)]
struct StoredTask {
    id: u32,
    t: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    n: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    s: Option<Vec<(u32, String)>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    g: Vec<String>,
    #[serde(default, skip_serializing_if = "is_todo")]
    st: Option<char>,
}

fn is_todo(c: &Option<char>) -> bool {
    c.is_none()
}

#[derive(Serialize, Deserialize)]
pub struct StoredBoard {
    next: u32,
    tasks: Vec<StoredTask>,
}

impl Board {
    pub fn stored(&self) -> StoredBoard {
        StoredBoard {
            next: self.next_id,
            tasks: self
                .tasks
                .values()
                .map(|t| {
                    let implicit = t.steps.len() == 1 && t.steps[0].id == 1 && t.steps[0].title == t.title;
                    StoredTask {
                        id: t.id,
                        t: t.title.clone(),
                        n: t.repeat_count,
                        s: if implicit || (t.steps.is_empty() && t.repeat_count.is_none()) {
                            None
                        } else {
                            Some(t.steps.iter().map(|s| (s.id, s.title.clone())).collect())
                        },
                        g: (1..=t.rounds())
                            .map(|i| t.steps.iter().map(|s| t.cell(i, s.id).map_or('?', |c| c.status.char())).collect())
                            .collect(),
                        st: (t.status != Cell::Todo).then(|| t.status.char()),
                    }
                })
                .collect(),
        }
    }

    pub fn from_stored(s: StoredBoard) -> Board {
        let mut tasks = BTreeMap::new();
        for st in s.tasks {
            let steps: Vec<Step> = match st.s {
                Some(v) => v.into_iter().map(|(id, title)| Step { id, title }).collect(),
                None if st.n.is_some_and(|n| n > 0) => vec![Step { id: 1, title: st.t.clone() }],
                None => Vec::new(),
            };
            let mut grid = Vec::new();
            for (i, row) in st.g.iter().enumerate() {
                for (step, c) in steps.iter().zip(row.chars()) {
                    if let Some(status) = Cell::from_char(c) {
                        grid.push(GridCell { iteration: i as u32 + 1, step_id: step.id, status });
                    }
                }
            }
            let status = st.st.and_then(Cell::from_char).unwrap_or(Cell::Todo);
            tasks.insert(st.id, Task { id: st.id, title: st.t, steps, repeat_count: st.n, grid, status });
        }
        let next = s.next.max(tasks.keys().next_back().map_or(1, |m| m + 1));
        Board { next_id: next, tasks }
    }
}

impl Serialize for Board {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.stored().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Board {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Board, D::Error> {
        StoredBoard::deserialize(d).map(Board::from_stored)
    }
}

#[cfg(test)]
mod tests;
