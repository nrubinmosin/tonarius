//! `tonarius_session_spawn`: a helper run in the background here, in the core, its account,
//! folder and role settled first. A spawn under way is on disk until a
//! helper comes of it (`SpawnUnderWay`).

pub(crate) mod account;
pub(super) mod background;
pub(super) mod folder;
mod named;
pub(crate) use named::{mode_word, MINE};
pub use named::{named, Unnamed};
mod role;
pub(super) mod settle;
mod taken;
pub(crate) use taken::Left;

use crate::agents::admission::{plain_text, refuse_project, refuse_tonarius};
use crate::agents::authority::{self, Need};
use crate::agents::late::{self, Asking, Ticket};
use crate::agents::operator::{self, Detail, Named, Question, Verdict};
use crate::agents::registry::{depth_of, reg, stands, top_chat, Registry, TOKEN_GONE};
use crate::agents::said::{first_words, TASK_CHARS};
use crate::agents::spawn::account::{allowed_account_dirs, list_provider, no_account, pick_from_list, signed_in, AccountChoice};
use crate::agents::spawn::background::{background_spec, spawn_background, Settled};
#[cfg(test)]
pub(crate) use crate::agents::spawn::background::{background_spec_for_test, background_spec_on_for_test};
use crate::agents::spawn::folder::caller_worktree;
use crate::agents::spawn::named::own_account;
use crate::agents::spawn::role::settle_role;
use crate::agents::spawn::taken::Taken;
use crate::provider::Provider;
use crate::throttle::now_ms;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// How many sessions under a line's top chat may be at work at once, all
/// generations counted, unless the person sets otherwise
/// (`Settings::max_helpers`), and the range they may set it in: each place is
/// a turn running, its CLI process and its tokens. A value past the range, in
/// a file written by hand, is held to it where it is read.
pub(crate) const HELPERS_DEFAULT: u32 = tonarius_window::starts::MAX_HELPERS;
pub(crate) const HELPERS_RANGE: std::ops::RangeInclusive<u32> = 1..=64;

/// The most sessions one line may have at work under its top chat, as the
/// person set it, held to `HELPERS_RANGE` whatever the file says. Reads the
/// settings file's stamp: called before any lock is held. The helpers' gate
/// reads it from there (background/places.rs `set_most`).
pub(crate) fn max_descendants() -> usize {
    let known = crate::settings::known();
    let most = known.as_ref().map_or(HELPERS_DEFAULT, |s| s.max_helpers);
    let most = most.clamp(*HELPERS_RANGE.start(), *HELPERS_RANGE.end()) as usize;
    // The default is not kept for the person's number: nothing starts until
    // that is read (`crate::starts`), and then it counts at once.
    if known.is_ok() {
        crate::background::set_most(most);
    }
    most
}

/// A child of a child may exist; a child of that may not have tools.
const MAX_TOOL_DEPTH: usize = 1;

/// What a helper is asked for. `None` is a default: the caller's own account and
/// folder, the account's and the project's settings for the model and the mode.
/// An agent's call says those in words (named.rs), Tonarius's own code leaves them.
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SpawnParams {
    pub provider: Option<String>,
    pub account: Option<AccountAsk>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    /// Codex's `approval_policy`, `approvals_reviewer` and `sandbox_mode`.
    pub approval: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals_reviewer: Option<String>,
    pub sandbox: Option<String>,
    /// Codex's `network.enabled` of a permission profile, on in its read-only
    /// sandbox, which `sandbox_mode` cannot say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_enabled: Option<bool>,
    pub folder: Option<String>,
    pub prompt: String,
    pub name: Option<String>,
    pub tools: Option<bool>,
    /// Deleted once its answer is out (see `reap`). This and the others not
    /// written with the record of a spawn under way are written beside it
    /// (`SpawnTaken`), as chat-ties.json has them.
    #[serde(skip_serializing)]
    pub auto_delete: Option<bool>,
    /// A background helper a core's going stopped mid-turn starts its next
    /// turn by itself under the core after it (`background::resume_stopped`).
    /// Kept in the settings it runs with.
    #[serde(skip_serializing)]
    pub resume_on_restart: Option<bool>,
    /// The `requestKey` the spawn came with, which notices name its answer by
    /// (said.rs `Request`); the retry itself is the dispatcher's.
    #[serde(skip_serializing)]
    pub request_key: Option<String>,
    /// Without the edit tools (Claude Code); in a read-only sandbox (Codex).
    pub read_only: Option<bool>,
    /// The agent it runs as: Claude Code's `--agent`.
    pub agent: Option<String>,
    /// Keeps the MCP servers and connectors its account has (claude.ai's,
    /// Codex's apps), which a helper otherwise starts without.
    #[serde(skip_serializing)]
    pub connectors: Option<bool>,
    /// What the helper and every session under it are to keep to, added word
    /// for word to what its caller was given (`Constraint`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraints: Option<String>,
}

/// One spawn's `constraints`, and the session whose spawn gave them. A
/// session's are its caller's, then its own spawn's: set once at the spawn,
/// never changed, and passed down whole to every session it starts. Text,
/// not enforcement: a session is told them as the last of its role layers
/// (library/role.rs), at every start and resume, and the mode it runs in
/// is what it was.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Constraint {
    pub from: String,
    pub text: String,
}

/// The most one spawn's constraints may hold, and a whole chain's, in bytes:
/// all of it goes into every turn of every session under it, and on a Codex
/// command line (library/role.rs `CODEX_ROLE_MAX`).
pub const CONSTRAINT_MAX: usize = 4 * 1024;
pub const CONSTRAINTS_MAX: usize = 16 * 1024;

/// The constraints a session carries, as its registry settings keep them
/// (`"constraints"`); none where it has none or they will not read.
pub fn constraints_of(settings: &serde_json::Value) -> Vec<Constraint> {
    serde_json::from_value(settings["constraints"].clone()).unwrap_or_default()
}

/// The chain a spawn by `caller` gives its helper: the caller's own, then
/// what the spawn adds, checked and held to the caps.
pub(super) fn constraints_for(caller: &str, carried: Vec<Constraint>, added: Option<&str>) -> Result<Vec<Constraint>, String> {
    let mut chain = carried;
    if let Some(text) = added.map(str::trim).filter(|t| !t.is_empty()) {
        plain_text(text).map_err(|e| format!("constraints: {e}"))?;
        if text.len() > CONSTRAINT_MAX {
            return Err(format!("constraints come to {} bytes, over the {CONSTRAINT_MAX} one spawn may add", text.len()));
        }
        chain.push(Constraint { from: caller.to_string(), text: text.to_string() });
    }
    let total: usize = chain.iter().map(|c| c.text.len()).sum();
    if total > CONSTRAINTS_MAX {
        return Err(format!(
            "constraints come to {total} bytes with those the caller carries, over the {CONSTRAINTS_MAX} a chain may hold"
        ));
    }
    Ok(chain)
}

/// `account` in a spawn: a name, or names to choose from (`pick_from_list`).
/// Once `spawn` has settled it, the one name taken.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub enum AccountAsk {
    One(String),
    List(Vec<String>),
}

impl SpawnParams {
    /// The account's name, once `spawn` has settled it.
    pub(super) fn account_name(&self) -> Option<&str> {
        match &self.account {
            Some(AccountAsk::One(name)) => Some(name),
            _ => None,
        }
    }
}

/// A `tonarius_session_spawn` taken on, in `chat-ties.json` until a helper has come of it and
/// its caller is owed by that: a core going before then leaves the caller an error
/// from the call, or nothing at all, and this is what the next core tells it from.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SpawnTaken {
    pub(super) request: u64,
    pub(super) caller: String,
    /// What was asked, its account and folder settled.
    pub(super) params: SpawnParams,
    /// What `params` does not write (`SpawnParams::auto_delete`).
    pub(super) auto_delete: Option<bool>,
    pub(super) resume_on_restart: bool,
    #[serde(default)]
    pub(super) connectors: bool,
    pub(super) in_worktree: Option<String>,
    pub(super) account_path: String,
    /// The session it came to, as soon as there is one (`spawn_is`).
    pub(super) helper: Option<String>,
    /// That session owes its caller by now, whatever has become of the debt since,
    /// and no core after this is to make it owe again (`take_up_spawns`).
    #[serde(default)]
    pub(super) owed_placed: bool,
    /// Read from what the last core left: no call waits on it any more.
    #[serde(skip)]
    pub(super) left_by_core: bool,
    /// Given up on, as far as starting goes: a helper still being made for it is
    /// refused (`spawn_is`), so what its caller is told stays true.
    #[serde(skip)]
    pub(super) settled: bool,
    /// What its caller is to be told, once worked out (`settle_spawns`).
    #[serde(skip)]
    pub(super) news: Option<String>,
}

/// A spawn's record for as long as its call runs, however that ends.
pub(super) struct SpawnUnderWay(pub(super) u64);

impl SpawnUnderWay {
    /// On disk before anything is made. `replaces`: the record of the spawn this
    /// asks for again, gone in the same hold, as two would start two after a restart.
    /// A place on its caller's line is promised to it first (background/places.rs
    /// `promise_place`), counted in the hold every helper turn is claimed under,
    /// with the turns at work and those waiting for a place there: two spawns at
    /// once cannot both take the last place, nor a spawn one a waiting turn is
    /// owed. Refused, nothing is recorded.
    pub(super) fn begin(
        caller: &str,
        params: &SpawnParams,
        account_path: &str,
        in_worktree: Option<&str>,
        replaces: Option<u64>,
    ) -> Result<SpawnUnderWay, String> {
        let most = max_descendants();
        let taken = SpawnTaken {
            request: 0,
            caller: caller.to_string(),
            params: params.clone(),
            auto_delete: params.auto_delete,
            resume_on_restart: params.resume_on_restart == Some(true),
            connectors: params.connectors == Some(true),
            in_worktree: in_worktree.map(str::to_owned),
            account_path: account_path.to_string(),
            helper: None,
            owed_placed: false,
            left_by_core: false,
            settled: false,
            news: None,
        };
        let request = {
            let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
            let request = r.next_request;
            r.next_request += 1;
            request
        };
        if crate::background::promise_place(caller, request, most).is_err() {
            let why = refusal(caller, &crate::background::lines(), most);
            refused_a_place(&mut reg().lock().unwrap_or_else(|e| e.into_inner()), caller);
            return Err(why);
        }
        {
            let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = replaces {
                r.spawns.remove(&old);
            }
            r.spawns.insert(request, SpawnTaken { request, ..taken });
            late::recorded(&mut r, true);
        }
        crate::background::save();
        Ok(SpawnUnderWay(request))
    }
}

/// Whether `caller` may spawn one more of the `most` its line may have at work
/// (`max_descendants`), as its line stands now: the early look, before folders
/// and logins are read; `begin` counts again where it promises the place.
fn room_now(caller: &str, most: usize) -> Result<(), String> {
    let lines = crate::background::lines();
    let taken = lines.taken(&lines.top(caller));
    if taken.in_use() + taken.waiting < most {
        return Ok(());
    }
    Err(refusal(caller, &lines, most))
}

/// What a caller refused a place for a spawn is told: what takes the places
/// on its line, and how it can free one itself.
fn refusal(caller: &str, lines: &crate::background::Lines, most: usize) -> String {
    let top = lines.top(caller);
    let taken = lines.taken(&top);
    let mut more = Vec::new();
    if taken.promised > 0 {
        more.push(format!("{} spawn(s) under way", taken.promised));
    }
    if taken.waiting > 0 {
        more.push(format!("{} turn(s) waiting for a place", taken.waiting));
    }
    let more = if more.is_empty() { String::new() } else { format!(", and {}", more.join(" and ")) };
    let full = if top == caller {
        let at_work = if taken.at_work.is_empty() { "none".to_string() } else { taken.at_work.join(", ") };
        format!("all {most} places under you are taken: at work {at_work}{more}")
    } else {
        format!("all {most} places on your line, under its top chat {top}, are taken: {} at work{more}", taken.at_work.len())
    };
    format!("{full}. {AT_WORK}. {}", free_first(caller, lines, &taken.at_work))
}

/// What takes a place, as a refusal for want of one says it.
const AT_WORK: &str = "A place is taken by a helper with a turn running or waiting on a question, and by a spawn under \
                       way; a helper between turns takes none, and text sent to one waits for a place rather than being \
                       refused";

/// What a caller refused a place can do: of the helpers at work on its line,
/// those under it are the only ones it can free, by waiting for a turn to end
/// or stopping it. One below the top of its line hears that the rest are its
/// top chat's to free, which is told (`refused_a_place`).
fn free_first(caller: &str, lines: &crate::background::Lines, at_work: &[String]) -> String {
    let own: Vec<&str> = at_work.iter().filter(|id| lines.below(caller, id)).map(String::as_str).collect();
    let own = if own.is_empty() { "none of them is under you".to_string() } else { format!("yours at work: {}", own.join(", ")) };
    let free = "wait for one of yours to end its turn (tonarius_session_wait), or stop one whose work you no longer need \
                (tonarius_session_stop), then try again";
    let top = lines.top(caller);
    if top == caller {
        return format!("{free} ({own})");
    }
    let chat = top_chat(&reg().lock().unwrap_or_else(|e| e.into_inner()), caller);
    if chat.as_deref() == Some(top.as_str()) {
        return format!("{free} ({own}). The rest are not yours to free; {top}, at the top of your line, is told");
    }
    format!("{free} ({own}). The rest are not yours to free")
}

/// A session below the top of its line refused a place: its top chat, the only
/// one that can free every place, hears of it once with its next notice, or
/// alone if no active debt can bring a notice. Refusals until then join the
/// one line; one after it was told starts another.
pub(in crate::agents) fn refused_a_place(r: &mut Registry, caller: &str) {
    let Some(top) = top_chat(r, caller).filter(|top| top != caller) else { return };
    let p = r.places_refused.entry(top).or_insert_with(|| PlacesRefused { since: Instant::now(), who: Vec::new() });
    if !p.who.iter().any(|w| w == caller) {
        p.who.push(caller.to_string());
    }
}

/// Sessions below a top chat refused a place since it was last told.
#[derive(Clone, Debug)]
pub(in crate::agents) struct PlacesRefused {
    pub(in crate::agents) who: Vec<String>,
    pub(in crate::agents) since: Instant,
}

impl PlacesRefused {
    /// The line its top chat's notice carries.
    pub(in crate::agents) fn line(&self) -> String {
        format!(
            "No place was left on your line for a helper of {} (tonarius_session_spawn refused: every place is taken by a \
             helper at work or a spawn under way). You can free any of them: wait for a turn under you to end, or stop \
             one whose work is no longer needed (tonarius_session_stop).",
            self.who.join(", ")
        )
    }
}

/// Where a caller's line stands against its cap (background/places.rs): the
/// places in use under its top chat — its helpers at work, every generation,
/// and its spawns under way, each session once; not the helpers between turns —
/// of how many there are, how many of those are under the caller itself, the
/// only ones it can free, and how many turns wait for a place.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Places {
    pub in_use: usize,
    pub of: usize,
    pub under_you: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub waiting: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn places_in(lines: &crate::background::Lines, caller: &str, most: usize) -> Places {
    let taken = lines.taken(&lines.top(caller));
    Places {
        in_use: taken.in_use(),
        of: most,
        under_you: taken.at_work.iter().filter(|id| lines.below(caller, id)).count() + lines.promised_under(caller),
        waiting: taken.waiting,
    }
}

/// `places_in` for `caller` now.
pub(in crate::agents) fn places(caller: &str) -> Places {
    let most = max_descendants();
    places_in(&crate::background::lines(), caller, most)
}

impl Drop for SpawnUnderWay {
    fn drop(&mut self) {
        {
            let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
            r.spawns.remove(&self.0);
            late::recorded(&mut r, false);
        }
        // Its helper's first turn has its place by now, or there is none to keep.
        crate::background::unpromise(self.0);
        crate::background::save();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spawned {
    pub id: String,
    /// Other live sessions in reach working in the same directory, the caller aside.
    pub same_folder: usize,
    /// What it runs on and with, whether its spawn named it or not.
    #[serde(flatten)]
    pub taken: Taken,
    /// With `account` as a list: the one taken, and why not the ones before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_choice: Option<AccountChoice>,
    #[serde(flatten)]
    pub(super) skipped: crate::codex::project_hooks::Skipped,
}

/// Why a spawn stopped where it did.
pub(super) enum Stopped {
    Refused(String),
    /// It is the operator's to let through (agents/authority.rs).
    Operator(Box<Asked>),
}

impl From<String> for Stopped {
    fn from(why: String) -> Stopped {
        Stopped::Refused(why)
    }
}

impl From<Unnamed> for Stopped {
    fn from(why: Unnamed) -> Stopped {
        Stopped::Refused(why.said())
    }
}

impl From<&str> for Stopped {
    fn from(why: &str) -> Stopped {
        Stopped::Refused(why.into())
    }
}

/// A spawn as the operator is asked about it: their yes is to this, whole, and
/// to nothing the spawn has become since.
#[derive(Clone, PartialEq)]
pub(super) struct Asked {
    need: Need,
    provider: Provider,
    account: String,
    account_path: String,
    /// Where it runs.
    folder: String,
    /// As its answer would say them (`Taken`).
    model: String,
    effort: String,
    /// How a list came down to `account`: the yes is to that one, and what the
    /// list would come to by now is not asked again.
    choice: Option<AccountChoice>,
}

impl Asked {
    /// What `now`, the same spawn settled again, differs in, for the refusal. Not its
    /// account's folder: another spelling of one is no change, and another folder is
    /// refused where the account is taken.
    fn changes(&self, now: &Asked) -> Vec<String> {
        let of = |a: &Asked| {
            let account = format!("{:?} ({})", a.account, a.provider.as_str());
            let mode = |m: &authority::Mode| format!("{} ({})", m.words, m.from);
            [
                ("its account", account),
                ("its folder", a.folder.clone()),
                ("its model", a.model.clone()),
                ("its effort", a.effort.clone()),
                ("its mode", mode(&a.need.child)),
                ("your own mode", mode(&a.need.parent)),
            ]
        };
        let both = of(self).into_iter().zip(of(now));
        both.filter(|((_, was), (_, is))| was != is).map(|((what, was), (_, is))| format!("{what} was {was} and is {is} now")).collect()
    }
}

/// What a yes given to something else comes to.
const NO_LONGER: &str = "what they allowed is no longer what this spawn comes to";

/// Starts a helper in the background on what was asked; returns once its first
/// turn is under way. One that is the operator's to let is refused.
#[cfg(any(test, tonarius_test))]
pub fn spawn(caller: &str, params: SpawnParams) -> Result<Spawned, String> {
    spawn_admitted(caller, &params, None, crate::background::start_on).map_err(|stopped| match stopped {
        Stopped::Refused(why) => why,
        Stopped::Operator(asked) => authority::refusal(&asked.need, asked.provider, "nobody asked them"),
    })
}

/// What starts a helper's first turn (`background::start_on`).
type Start = fn(&str, crate::background::Spec, &str, Option<u64>) -> Result<crate::codex::project_hooks::Skipped, String>;

/// Not across a wait for the operator: a power-off waits for what is let in
/// here.
fn spawn_admitted(caller: &str, params: &SpawnParams, granted: Option<&Asked>, start: Start) -> Result<Spawned, Stopped> {
    crate::power::admitted(|| Ok(spawn_through(caller, params.clone(), None, granted, start))).unwrap_or_else(|why| Err(why.into()))
}

/// `tonarius_session_spawn`: one that needs the operator's yes is a request that
/// may outlive its call (late.rs).
pub fn spawn_asking(caller: &str, params: SpawnParams, this: &crate::mcp::Call) -> Result<serde_json::Value, String> {
    spawn_asking_on(caller, params, this, crate::background::start_on)
}

fn spawn_asking_on(caller: &str, params: SpawnParams, this: &crate::mcp::Call, start: Start) -> Result<serde_json::Value, String> {
    let asked = match spawn_admitted(caller, &params, None, start) {
        Ok(made) => return Ok(serde_json::json!(made)),
        Err(Stopped::Refused(why)) => return Err(why),
        Err(Stopped::Operator(asked)) => asked,
    };
    let by = caller.to_owned();
    late::run(caller, asking(&params, this.asks()), this, move |ticket| {
        let made = once_allowed(ticket, &by, params, &asked, |params, granted| spawn_admitted(&by, params, granted, start))?;
        Ok(serde_json::json!(made))
    })
}

/// A spawn as a request to the person, by the name it was given or its
/// prompt's first words: cut, and quoted so that no name ends its own quotes.
pub(super) fn asking(params: &SpawnParams, print: &str) -> Asking {
    let name = params.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
    let name = name
        .or_else(|| crate::pty::title_from_prompt(&params.prompt))
        .map_or(String::new(), |n| format!(" {:?}", n.chars().take(80).collect::<String>()));
    Asking { tool: late::SPAWN, called: format!("{}{name}", late::SPAWN), print: print.into() }
}

/// What the operator lets a helper have by letting it start, beside its mode:
/// how far it reaches, and what it is told to do.
fn covers(params: &SpawnParams, asked: &Asked) -> Vec<Detail> {
    let yes = |on: Option<bool>, what: &str| if on == Some(true) { what.to_string() } else { "no".to_string() };
    let agent = params.agent.as_deref().filter(|a| !a.trim().is_empty());
    // One line: a short request is to be read whole on the smallest screen. A Codex
    // one is a line longer by its mode's third part, and is scrolled there.
    let mut out = vec![
        Detail::new("model", format!("{}, effort {}", asked.model, asked.effort)),
        Detail::new("tools", yes(params.tools, "yes: it may start and answer helpers of its own through Tonarius")),
        Detail::new("connectors", yes(params.connectors, "yes: its account's own MCP servers and connectors")),
    ];
    if let Some(agent) = agent {
        out.push(Detail::new("agent", format!("{agent}: {}", taken::AGENT_MAY)));
    }
    if params.read_only == Some(true) {
        out.push(Detail::new("readOnly", "yes: without the edit tools"));
    }
    if params.resume_on_restart == Some(true) {
        out.push(Detail::new("resumeOnRestart", "yes: it goes on by itself after Tonarius restarts"));
    }
    if let Some(constraints) = params.constraints.as_deref().filter(|c| !c.trim().is_empty()) {
        out.push(Detail::new("constraints", constraints));
    }
    out.push(Detail::new("prompt", params.prompt.clone()));
    out
}

/// Puts the spawn `asked` is of to the operator, and does it again as `work`
/// with their yes. That settles everything afresh, so an account or a config
/// that changed meanwhile is seen, and one the yes was not for is refused.
pub(super) fn once_allowed(
    ticket: &Ticket,
    caller: &str,
    mut params: SpawnParams,
    asked: &Asked,
    work: impl FnOnce(&SpawnParams, Option<&Asked>) -> Result<Spawned, Stopped>,
) -> Result<Spawned, String> {
    let Asked { need, provider, account, folder, .. } = asked;
    let question = Question {
        kind: "spawn",
        session: Named::of(caller),
        session_mode: format!("{} ({})", need.parent.words, need.parent.from),
        helper: None,
        provider: provider.as_str(),
        asks: need.child.words.clone(),
        details: covers(&params, asked),
        reach: operator::Reach::Helper,
        from: need.child.from.clone(),
        account: Some(account.clone()),
        folder: Some(folder.clone()),
        changes: Vec::new(),
    };
    match ticket.heard(operator::ask(question, &|| ticket.stands())) {
        Verdict::Allowed => {}
        verdict => return Err(authority::refusal(need, *provider, &verdict.why())),
    }
    // Where it was shown to run. One that named no folder takes its caller's,
    // which a helper whose turn has ended may be out of by now.
    params.folder = params.folder.filter(|f| !f.trim().is_empty()).or_else(|| Some(folder.clone()));
    ticket.act(|| match work(&params, Some(asked)) {
        Ok(made) => Ok(made),
        Err(Stopped::Refused(why)) => Err(why),
        Err(Stopped::Operator(now)) => {
            let changes = asked.changes(&now).join("; ");
            Err(not_as_allowed(&format!("{changes}. Spawn it again, and they are asked about it as it is then")))
        }
    })
}

/// `spawn`, up to the operator's yes where it needs one that `granted` is not.
/// `replaces`: the record of the spawn this asks for again. Either is of one
/// account, by its folder: that one is taken, or none. `start` starts its helper's
/// first turn.
fn spawn_through(
    caller: &str,
    mut params: SpawnParams,
    replaces: Option<&SpawnTaken>,
    granted: Option<&Asked>,
    start: impl FnOnce(&str, crate::background::Spec, &str, Option<u64>) -> Result<crate::codex::project_hooks::Skipped, String>,
) -> Result<Spawned, Stopped> {
    if params.prompt.trim().is_empty() {
        return Err("prompt is required".into());
    }
    // Before an account is chosen or the operator asked: which accounts are
    // closed to agents is not known.
    crate::starts::settings_known()?;
    // Kept on disk with the spawn, and read back as it was asked: never as keys.
    plain_text(&params.prompt)?;
    // A blank folder is none named, as `tonarius_account_get` has it.
    params.folder = params.folder.take().filter(|f| !f.trim().is_empty());
    // Off the registry lock: this reads the CLI's registry from disk. A
    // helper works where its caller does, in the worktree its CLI made for it
    // as well.
    let worktree = if params.folder.is_none() { caller_worktree(caller) } else { Ok(None) };
    let most = max_descendants();
    // Early, before folders and logins are read, and off the registry's lock,
    // as the helpers' is taken for it; `begin` counts again.
    let room = room_now(caller, most);
    let me = {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let me = r.known.get(caller).cloned().ok_or("caller is not a registered session")?;
        // Its depth and constraints, read below, change as a helper is handed
        // over to the person: read only while the call's token stands for it.
        if !stands(&r, caller) {
            return Err(TOKEN_GONE.into());
        }
        if let Err(e) = room {
            refused_a_place(&mut r, caller);
            return Err(e.into());
        }
        if params.tools.unwrap_or(false) && depth_of(&r, caller) >= MAX_TOOL_DEPTH {
            return Err("a session this deep cannot spawn sessions with tools of their own".into());
        }
        me
    };
    // What the caller carries, then what this spawn adds: nothing a caller
    // asks takes one off (`Constraint`).
    let constraints = constraints_for(caller, constraints_of(&me.settings), params.constraints.as_deref())?;
    // Off the registry lock: what follows reads folders and login files,
    // and every Claude Code session's hook waits on this lock with its next
    // step behind it (activity/sample.rs `sample` has the same care).
    if params.folder.is_none() {
        params.folder = Some(worktree?.unwrap_or_else(|| me.folder.clone()));
    }
    // Tonarius's own folders, the accounts and the Library among them, are refused
    // before anything in them, a `.git` too, is read, and then a worktree of a
    // repository in one. A blank one (a caller registered with none) holds all.
    if let Some(dir) = params.folder.as_deref().filter(|d| !d.trim().is_empty()) {
        refuse_tonarius(dir)?;
    }
    // A folder inside a CLI-made worktree files the helper under the
    // worktree's project, like the chat it came from; it runs in that
    // worktree. Classification checks the Git registration on plain local
    // paths (`checkout::project_of`). One that is gone is known by its shape
    // alone, so the project is refused in those folders in turn.
    let mut in_worktree = None;
    if let Some(project) = params.folder.as_deref().and_then(crate::checkout::project_of) {
        refuse_project(params.folder.as_deref().unwrap_or_default(), &project)?;
        in_worktree = params.folder.replace(project);
    }
    let allowed = allowed_account_dirs()?;
    if let Some(yes) = granted {
        params.account = Some(AccountAsk::One(yes.account.clone()));
        params.provider = Some(yes.provider.as_str().into());
    }
    let (one, list) = match params.account.take() {
        Some(AccountAsk::One(name)) => (Some(name), None),
        Some(AccountAsk::List(names)) => (None, Some(names)),
        None => (None, None),
    };
    let provider = match params.provider.as_deref() {
        // An account runs one provider only: one named that the
        // caller's provider has no account of brings its own.
        None => match one.as_deref() {
            Some(name) if !allowed.iter().any(|a| a.provider == me.provider && a.name == name) => {
                allowed.iter().find(|a| a.name == name).map_or(me.provider, |a| a.provider)
            }
            _ => me.provider,
        },
        Some("claude") => Provider::Claude,
        Some("codex") => Provider::Codex,
        Some(other) => return Err(format!("unknown provider {other}; use claude or codex").into()),
    };
    // None named is the caller's own: whose quota a helper uses is never picked
    // for the caller.
    let own = match (&list, &one) {
        (None, None) => Some(own_account(&me, params.provider.is_some().then_some(provider), &allowed)?),
        _ => None,
    };
    let provider = match (&list, &own) {
        (Some(names), _) => list_provider(names, &allowed, params.provider.is_some().then_some(provider), me.provider)?,
        (None, Some(own)) => own.provider,
        (None, None) => provider,
    };
    settle_role(&mut params, provider)?;
    params.provider = Some(provider.as_str().to_string());
    let picked = match &list {
        Some(names) => {
            // A copy, and off the lock: choosing reads login files.
            let usage = reg().lock().unwrap_or_else(|e| e.into_inner()).usage.clone();
            Some(pick_from_list(names, provider, &allowed, &usage, |a| signed_in(provider, &a.path), now_ms())?)
        }
        None => None,
    };
    let (account, account_choice) = match (picked, own, one) {
        (Some((a, choice)), ..) => (a, Some(choice)),
        (_, Some(own), _) => (own, None),
        (.., one) => {
            let name = one.unwrap_or_default();
            let named = allowed.iter().find(|a| a.provider == provider && a.name == name);
            let settled = granted.map(|yes| &yes.account_path).or(replaces.map(|s| &s.account_path));
            match (named, settled) {
                (Some(a), Some(path)) if !crate::checkout::same_place_read(&a.path, path) => {
                    return Err(another_account(&name, granted.is_some()).into())
                }
                (Some(a), _) => (a.clone(), granted.and_then(|yes| yes.choice.clone())),
                (None, _) => {
                    let why = no_account(Some(provider), &name);
                    return Err(if granted.is_some() { not_as_allowed(&why) } else { why }.into());
                }
            }
        }
    };
    crate::account_blocks::check(provider, &account.path)?;
    params.account = Some(AccountAsk::One(account.name.clone()));
    let run_in = in_worktree.clone().or_else(|| params.folder.clone()).unwrap_or_default();
    // A folder the helper's CLI could not start in (pty/folder.rs), said to
    // the caller now rather than as a first turn that fails.
    if let Some(why) = crate::pty::folder_refusal(&run_in, false) {
        return Err(why.into());
    }
    // Once, and what is judged, shown, started and answered with is this one: the
    // CLI's files may change at any time.
    let spec = background_spec(&params, provider, &account.path, &run_in)?;
    let taken = Taken::of(&params, &spec, params.auto_delete.unwrap_or(true));
    let (unrestricted, need) = authority::of_spawn(caller, &spec);
    let by_operator = need.is_some();
    match need {
        Some(need) => {
            let (model, effort) = (taken.model.clone(), taken.effort.clone());
            let (name, path) = (account.name.clone(), account.path.clone());
            let choice = account_choice.clone();
            let asked = Asked { need, provider, account: name, account_path: path, folder: run_in, model, effort, choice };
            if granted.is_none_or(|yes| !yes.changes(&asked).is_empty()) {
                return Err(Stopped::Operator(Box::new(asked)));
            }
        }
        // Held now, by its config or its caller's own leave: another helper than
        // the one shown.
        None if granted.is_some() => {
            return Err(not_as_allowed("it needs no yes of theirs by now, so spawn it again for what it is now").into());
        }
        None => {}
    }

    let under_way = SpawnUnderWay::begin(caller, &params, &account.path, in_worktree.as_deref(), replaces.map(|s| s.request))?;
    let settled = Settled { taken, request: under_way.0, constraints, unrestricted, by_operator };
    let made = spawn_background(caller, params, spec, settled, start)?;
    Ok(Spawned { account_choice, ..made })
}

/// Why a spawn whose account was settled before does not take the one of that
/// name there is now. `allowed`: it was settled by the operator's yes.
fn another_account(name: &str, allowed: bool) -> String {
    let than = |the_one: &str| {
        format!(
            "the account {name:?} agents may use now is in another folder than the one {the_one}, or Tonarius cannot read one of the two"
        )
    };
    match allowed {
        true => not_as_allowed(&than("they allowed")),
        false => than("this spawn was taken on for"),
    }
}

/// The refusal of a spawn the operator allowed that is another one by now.
fn not_as_allowed(why: &str) -> String {
    format!("the operator allowed this helper, but {NO_LONGER}: {why}. No helper was started")
}

/// The helper a spawn came to, as soon as it is registered and before its CLI is
/// started: what the spawn asked of it that `register` does not carry goes on it
/// now, as a core may go before the spawn gets any further, and from here on
/// `take_up_spawns` finds it. Refused for a spawn given up on (`settle_spawns`),
/// whose caller has been or is being told so: the helper goes unstarted rather
/// than a second one run or what was said prove false.
pub(super) fn spawn_is(request: u64, id: &str) -> Result<(), String> {
    {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = r.spawns.get_mut(&request).filter(|s| !s.settled) else {
            r.known.remove(id);
            crate::agents::registry::revoke(&mut r, id);
            return Err("Tonarius's core has since given up on this spawn".into());
        };
        s.helper = Some(id.to_string());
        let task = first_words(&s.params.prompt, TASK_CHARS);
        if let Some(task) = task {
            r.tasks.insert(id.to_string(), task);
        }
    }
    crate::background::save();
    Ok(())
}

/// The helpers' settings the window shows: how many places a line has
/// (`max_descendants`), the range it may be set in, and whether chats may
/// read and change Tonarius's settings.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperSettings {
    pub max_helpers: u32,
    pub min: u32,
    pub max: u32,
    pub delegate_auto_compact_tokens: u32,
    pub agent_settings: bool,
}

pub fn helper_settings() -> HelperSettings {
    helper_settings_of(&crate::settings::get())
}

/// As they are in force: a number out of its range in the file is held to it.
pub(crate) fn helper_settings_of(s: &crate::settings::Settings) -> HelperSettings {
    HelperSettings {
        max_helpers: s.max_helpers.clamp(*HELPERS_RANGE.start(), *HELPERS_RANGE.end()),
        min: *HELPERS_RANGE.start(),
        max: *HELPERS_RANGE.end(),
        delegate_auto_compact_tokens: crate::settings::delegate_auto_compact_tokens(s.delegate_auto_compact_tokens).unwrap_or(0),
        agent_settings: s.agent_settings,
    }
}

pub fn set_delegate_auto_compact_tokens(tokens: u32) -> Result<HelperSettings, String> {
    let tokens = crate::settings::delegate_auto_compact_tokens(tokens).unwrap_or(0);
    crate::settings::update(|s| s.delegate_auto_compact_tokens = tokens)?;
    Ok(helper_settings())
}

pub fn set_agent_settings(on: bool) -> Result<HelperSettings, String> {
    crate::settings::update(|s| s.agent_settings = on)?;
    crate::log::info("agents", &format!("chats may read and change Tonarius's settings: {on}"));
    Ok(helper_settings())
}

/// More places are more processes under one chat, each its CLI and its tokens.
pub fn set_max_helpers(n: u32) -> Result<HelperSettings, String> {
    let n = n.clamp(*HELPERS_RANGE.start(), *HELPERS_RANGE.end());
    crate::settings::update(|s| s.max_helpers = n)?;
    max_helpers_changed();
    Ok(helper_settings())
}

/// The saved number is in force, whoever saved last; with more, turns waiting
/// for a place start now.
pub(crate) fn max_helpers_changed() {
    max_descendants();
    crate::background::wake();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::persist::{chats_now, ties_in};
    use crate::agents::registry::{reg, register};
    use crate::agents::teardown::forget;

    #[test]
    fn account_comes_as_a_name_or_a_list_and_goes_out_as_a_name() {
        let p: SpawnParams =
            serde_json::from_value(serde_json::json!({ "prompt": "x", "account": "a", "readOnly": true, "agent": "checker" })).unwrap();
        assert_eq!(p.account_name(), Some("a"));
        assert_eq!(p.read_only, Some(true));
        assert_eq!(p.agent.as_deref(), Some("checker"));
        let p: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "x", "account": ["a", "b"] })).unwrap();
        assert!(matches!(p.account, Some(AccountAsk::List(ref l)) if l.len() == 2));
        assert_eq!(p.account_name(), None, "not settled yet");
        let p = SpawnParams { account: Some(AccountAsk::One("a".into())), ..Default::default() };
        let out = serde_json::to_value(&p).unwrap();
        assert_eq!(out["account"], "a", "a record on disk reads a string");
    }

    #[test]
    fn a_spawn_is_on_disk_for_as_long_as_it_is_under_way() {
        let params: SpawnParams =
            serde_json::from_value(serde_json::json!({ "prompt": "go", "resumeOnRestart": true, "autoDelete": true })).unwrap();
        let saved = |request: u64| chats_now().spawns.into_iter().find(|s| s.request == request);
        let under_way = SpawnUnderWay::begin("uw-caller", &params, "C:\\acc\\anthropic\\one", Some("C:\\p\\wt"), None).unwrap();
        let request = under_way.0;
        let s = saved(request).unwrap();
        assert_eq!((s.caller.as_str(), s.params.prompt.as_str(), s.in_worktree.as_deref()), ("uw-caller", "go", Some("C:\\p\\wt")));
        assert!(s.resume_on_restart && s.auto_delete == Some(true));
        // Its helper registers, and its task goes on it.
        register("uw-helper", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("uw-caller"), false, serde_json::json!({}));
        spawn_is(request, "uw-helper").unwrap();
        assert_eq!(saved(request).unwrap().helper.as_deref(), Some("uw-helper"));
        assert_eq!(ties_in(&reg().lock().unwrap(), "uw-helper").unwrap().task.as_deref(), Some("go"));
        drop(under_way);
        assert!(saved(request).is_none(), "seen through, nothing is left to tell");
        // A record another version wrote, with fields this one does not know,
        // still reads.
        let other = serde_json::json!({
            "request": 7, "caller": "c", "params": { "prompt": "go", "unknown": true }, "autoDelete": null,
            "resumeOnRestart": false, "unknown": ["a"], "inWorktree": null, "accountPath": "a", "helper": null
        });
        let back: SpawnTaken = serde_json::from_value(other).expect("another version's chat-ties.json reads");
        assert_eq!(back.params.prompt, "go");
        forget("uw-helper");
    }

    /// The answer names the account whichever way the spawn did, and the choice
    /// of a list with it. None named is the caller's own, whatever others there are.
    #[test]
    fn a_spawns_answer_names_the_account_it_runs_on() {
        use crate::settings::OwnSettings;
        let own = OwnSettings::new("spawn-account", None);
        let accounts = own.dir.join("accounts");
        for name in ["mine", "other"] {
            std::fs::create_dir_all(accounts.join("anthropic").join(name)).unwrap();
        }
        let login = r#"{"claudeAiOauth": {"accessToken": "a", "refreshToken": "r"}}"#;
        std::fs::write(accounts.join("anthropic/other/.credentials.json"), login).unwrap();
        let closed =
            |names: &[&str]| own.write(&serde_json::json!({ "accountsRoot": accounts, "agentBlockedAccounts": names }).to_string());
        let project = tempfile::tempdir().unwrap();
        let caller = "answer-account";
        let mine = accounts.join("anthropic").join("mine");
        register(caller, Provider::Claude, &project.path().to_string_lossy(), &mine.to_string_lossy(), None, true, serde_json::json!({}));
        let answer = |account: serde_json::Value| {
            let params = serde_json::json!({ "prompt": "go", "permissionMode": "plan", "account": account });
            let params: SpawnParams = serde_json::from_value(params).unwrap();
            let made = match spawn_through(caller, params, None, None, |_, _, _, _| Ok(Default::default())) {
                Ok(made) => made,
                Err(Stopped::Refused(why)) => return Err(why),
                Err(Stopped::Operator(_)) => panic!("the operator is not asked for a plan"),
            };
            let on = reg().lock().unwrap().known[&made.id].account.clone();
            forget(&made.id);
            let said = serde_json::json!(made);
            assert_eq!(said["account"], on.as_str());
            Ok(said)
        };
        closed(&[]);
        assert_eq!(answer(serde_json::Value::Null).unwrap()["account"], "mine", "not signed in, and its own all the same");
        let said = answer("other".into()).unwrap();
        assert_eq!((&said["account"], &said["accountChoice"]), (&serde_json::json!("other"), &serde_json::Value::Null));
        let said = answer(serde_json::json!(["mine", "other"])).unwrap();
        assert_eq!((&said["account"], &said["accountChoice"]["account"]), (&serde_json::json!("other"), &serde_json::json!("other")));
        closed(&["claude/mine"]);
        let why = answer(serde_json::Value::Null).unwrap_err();
        assert!(why.contains("not one agents may use"), "the caller's own is closed, and no other is taken: {why}");
        forget(caller);
    }

    /// The accounts and the Library kept outside the data folder take no helper, by
    /// a folder that is named or by the caller's own, and `tonarius_account_get` reads
    /// no settings there. The settings as they are at the call decide.
    #[test]
    fn a_spawn_into_the_accounts_or_the_library_is_refused() {
        use crate::agents::list::account_get;
        let own = crate::settings::OwnSettings::new("spawn-kept", None);
        let place = tempfile::tempdir().unwrap();
        let at = |name: &str| place.path().join(name);
        for name in ["accounts/anthropic/mine", "library/skills", "project"] {
            std::fs::create_dir_all(at(name)).unwrap();
        }
        let keep = |library: &str| {
            own.write(&serde_json::json!({ "accountsRoot": at("accounts"), "library": { "source": at(library) } }).to_string())
        };
        keep("library");
        let caller = "spawn-kept";
        let text = |path: std::path::PathBuf| path.to_str().unwrap().to_owned();
        let works_in = |folder: &str| {
            register(caller, Provider::Claude, &text(at(folder)), &text(at("accounts/anthropic/mine")), None, true, serde_json::json!({}))
        };
        let spawned = |folder: Option<&str>| {
            let params = serde_json::json!({ "prompt": "go", "permissionMode": "plan", "folder": folder.map(|f| text(at(f))) });
            match spawn_through(caller, serde_json::from_value(params).unwrap(), None, None, |_, _, _, _| Ok(Default::default())) {
                Ok(made) => {
                    forget(&made.id);
                    Ok(())
                }
                Err(Stopped::Refused(why)) => Err(why),
                Err(Stopped::Operator(_)) => panic!("the operator is not asked for a plan"),
            }
        };
        let read = |folder: Option<&str>| {
            let folder = folder.map(|f| crate::boundary::AbsPath::try_from(text(at(f))).unwrap());
            account_get(caller, "mine", None, folder).map(drop)
        };
        works_in("project");
        for (folder, kind) in [
            ("accounts", "accounts folder"),
            ("accounts/anthropic/mine", "accounts folder"),
            ("", "accounts folder"),
            ("library/skills", "Library folder"),
        ] {
            for refused in [spawned(Some(folder)), read(Some(folder))] {
                assert!(refused.as_ref().is_err_and(|why| why.contains(kind)), "{folder}: {refused:?}");
            }
        }
        assert_eq!((spawned(Some("project")), read(Some("project"))), (Ok(()), Ok(())), "a neighbor");
        keep("project");
        for refused in [spawned(None), read(None)] {
            assert!(refused.as_ref().is_err_and(|why| why.contains("Library folder")), "the caller's own: {refused:?}");
        }
        // Of another length, as settings written twice in one tick of the disk's
        // clock are told apart by it.
        keep("library/skills");
        assert_eq!((spawned(None), read(None)), (Ok(()), Ok(())), "kept elsewhere by now");
        forget(caller);
    }

    /// `"mine"` is the worktree the caller works in, one of Codex's in an account
    /// too, or a refusal: never the project's folder in its place.
    #[test]
    fn a_callers_own_worktree_is_where_mine_runs_or_the_call_is_refused() {
        use crate::agents::list::account_get;
        use crate::checkout::{register_linked, same_place};
        let own = crate::settings::OwnSettings::new("spawn-trees", None);
        let place = tempfile::tempdir().unwrap();
        let at = |name: &str| place.path().join(name);
        for name in ["accounts/anthropic/mine", "library", "project"] {
            std::fs::create_dir_all(at(name)).unwrap();
        }
        let keep = |library: &str| {
            own.write(&serde_json::json!({ "accountsRoot": at("accounts"), "library": { "source": at(library) } }).to_string())
        };
        keep("library");
        let caller = "spawn-trees";
        let text = |path: std::path::PathBuf| path.to_str().unwrap().to_owned();
        register(caller, Provider::Claude, &text(at("project")), &text(at("accounts/anthropic/mine")), None, true, serde_json::json!({}));
        let (codex, claude) = ("accounts/openai/pine/worktrees/0a1b/project", "project/.claude/worktrees/c");
        // Enough of a repository for Git to say what it ignores.
        for name in ["objects", "refs"] {
            std::fs::create_dir_all(at("project/.git").join(name)).unwrap();
        }
        std::fs::write(at("project/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        for (id, tree) in [("x", codex), ("c", claude)] {
            register_linked(&at("project"), &at(tree), id);
            std::fs::write(at("project/.git/worktrees").join(id).join("HEAD"), "ref: refs/heads/main\n").unwrap();
            for folder in ["src", "out/deep", "sub/src", "clone/.git"] {
                std::fs::create_dir_all(at(tree).join(folder)).unwrap();
            }
            std::fs::write(at(tree).join(".gitignore"), "/out/\n").unwrap();
            let store = at("project/.git/worktrees").join(id).join("modules/sub");
            std::fs::create_dir_all(&store).unwrap();
            std::fs::write(at(tree).join("sub/.git"), format!("gitdir: {}\n", store.display())).unwrap();
        }
        // Where a spawn and a read of the account go with the shell in `shell`.
        let mine = |shell: &str| {
            crate::background::take_up_for_test(caller, &text(at(shell)), 1, &[], None);
            let params = serde_json::json!({ "prompt": "go", "permissionMode": "plan" });
            let made = spawn_through(caller, serde_json::from_value(params).unwrap(), None, None, |_, _, _, _| Ok(Default::default()));
            let read = account_get(caller, "mine", None, None).map(drop);
            crate::background::remove(caller);
            match made {
                Ok(made) => {
                    forget(&made.id);
                    assert_eq!(read, Ok(()), "{shell}");
                    Ok(made.taken.folder)
                }
                Err(Stopped::Refused(why)) => {
                    assert_eq!(read.as_ref(), Err(&why), "{shell}");
                    Err(why)
                }
                Err(Stopped::Operator(_)) => panic!("the operator is not asked for a plan"),
            }
        };
        let runs_in = |shell: &str, folder: &str| {
            let ran = mine(shell);
            assert!(ran.as_ref().is_ok_and(|ran| same_place(ran, &text(at(folder)))), "{shell}: {ran:?}");
        };
        let refused = |shell: &str, words: &[&str]| {
            let why = mine(shell).unwrap_err();
            assert!(words.iter().all(|word| why.contains(word)), "{shell}: {why}");
        };
        for tree in [codex, claude] {
            runs_in(tree, tree);
            // In a folder Git ignores, a submodule and a clone of its own too.
            for folder in ["src", "out", "out/deep", "sub", "sub/src", "clone"] {
                runs_in(&format!("{tree}/{folder}"), tree);
            }
        }
        // A shell that went elsewhere is in no worktree of the caller's.
        runs_in("accounts/anthropic/mine", "project");
        runs_in("library", "project");

        // One of another project, in either place.
        let others = ["accounts/openai/pine/worktrees/2c3d/other", "other/.claude/worktrees/c"];
        for (id, tree) in ["x", "c"].into_iter().zip(others) {
            register_linked(&at("other"), &at(tree), id);
            runs_in(tree, "project");
        }
        // Its project closed, and nothing else of it.
        keep("other");
        for tree in others {
            runs_in(tree, "project");
        }

        // The project, then the worktree, opened by a link.
        let works_in = |folder: &str| {
            forget(caller);
            register(caller, Provider::Claude, &text(at(folder)), &text(at("accounts/anthropic/mine")), None, true, serde_json::json!({}));
        };
        keep("library");
        register_linked(&at("project"), &at("trees/x"), "l");
        crate::checkout::link_dir(&at("to-project"), &at("project"));
        crate::checkout::link_dir(&at("to-codex"), &at(codex));
        for (folder, shell, tree) in [
            ("to-project", "to-project/.claude/worktrees/c", claude),
            ("to-project", "to-project/.claude/worktrees/c/src", claude),
            ("to-project", claude, claude),
            ("project", "to-project/.claude/worktrees/c", claude),
            ("to-project", codex, codex),
            ("to-project", "to-codex/src", codex),
            ("project", "to-codex", codex),
            ("to-project", others[0], "project"),
            // Started in a folder of the project, or in a worktree of its own.
            ("project/src", codex, codex),
            ("project/src", claude, claude),
            (claude, codex, codex),
            (codex, codex, codex),
            (claude, claude, claude),
            (codex, claude, claude),
            // In a worktree a person made, with the CLI's own at the main checkout.
            ("trees/x", claude, claude),
            ("trees/x", "to-project/.claude/worktrees/c/src", claude),
            ("trees/x", codex, codex),
            ("trees/x", "trees/x", "trees/x"),
            ("trees/x", others[1], "trees/x"),
        ] {
            std::fs::create_dir_all(at("project/src")).unwrap();
            works_in(folder);
            runs_in(shell, tree);
        }

        // Its own, and closed.
        for folder in ["project", "to-project"] {
            works_in(folder);
            keep(claude);
            refused(claude, &["Library folder"]);
            refused("to-project/.claude/worktrees/c/src", &["Library folder"]);
            keep("project");
            refused(codex, &["belongs to a repository that", "Library folder"]);
            keep("library/skills");
        }
        // Its own by its place or by what it names, with Git's record gone.
        for id in ["x", "c"] {
            std::fs::remove_dir_all(at("project/.git/worktrees").join(id)).unwrap();
        }
        for folder in ["project", "to-project"] {
            works_in(folder);
            refused(codex, &["accounts folder", "Git does not confirm it", "`git worktree repair`, run in the worktree"]);
            refused(claude, &["Git does not confirm it", "name the folder to use", "`git worktree repair <the worktree>`"]);
        }

        // The accounts on a drive that is not there, or on Unix on another host, where
        // nothing is looked at: one of Codex's there may be the caller's.
        #[cfg(windows)]
        let away = ('D'..='Z').rev().map(|drive| format!(r"{drive}:\")).find(|drive| !std::path::Path::new(drive).exists()).unwrap();
        #[cfg(not(windows))]
        let away = "/net/tonarius-no-such-host/";
        own.write(&serde_json::json!({ "accountsRoot": format!("{away}kept-accounts") }).to_string());
        for shell in ["project", "project/src"] {
            let shell = format!("{away}kept-accounts/openai/pine/worktrees/0a1b/{shell}");
            refused(&shell, &["on a share or a drive that is not there", "name the folder to use"]);
        }
        // One of Claude Code's is no worktree of a repository on this computer, and may be
        // one of a folder that is not.
        let tree = format!("{away}project/.claude/worktrees/c");
        let mut shells = vec![format!("{away}elsewhere/project"), tree.clone()];
        if cfg!(windows) {
            shells.push(r"\\tonarius-no-such-host\share\project\.claude\worktrees\c".into());
        }
        let none = |shell: &str| {
            crate::background::take_up_for_test(caller, shell, 1, &[], None);
            assert_eq!(caller_worktree(caller), Ok(None), "{shell}");
            crate::background::remove(caller);
        };
        shells.iter().for_each(|shell| none(shell));
        works_in(&format!("{away}trees/x"));
        none(&shells[0]);
        for shell in &shells[1..] {
            refused(shell, &["on a share or a drive that is not there", "name the folder to use"]);
        }
        works_in(&tree);
        none(&tree);
        forget(caller);
    }

    /// A yes is to one account, model and mode, who answers its asks included: the
    /// spawn goes on with those or not at all, whatever its list, its account's
    /// settings or the accounts' place have come to by then.
    #[test]
    fn a_yes_holds_for_what_it_was_shown_with_alone() {
        use crate::settings::OwnSettings;
        crate::codex::config::use_empty_machine_layers_for_test();
        if crate::claude::defaults::managed_mode_for_test() {
            return;
        }
        let own = OwnSettings::new("spawn-yes", None);
        let accounts = own.dir.join("accounts");
        let at = |name: &str| accounts.join(name);
        let login = r#"{"claudeAiOauth": {"accessToken": "a", "refreshToken": "r"}}"#;
        for name in ["anthropic/orchid", "anthropic/maple", "openai/pine"] {
            std::fs::create_dir_all(at(name)).unwrap();
            std::fs::write(at(name).join(".credentials.json"), login).unwrap();
        }
        let runs = |name: &str, mode: &str, model: &str| {
            let settings = serde_json::json!({ "model": model, "permissions": { "defaultMode": mode } });
            std::fs::write(at(name).join("settings.json"), settings.to_string()).unwrap();
        };
        runs("anthropic/orchid", "bypassPermissions", "opus");
        runs("anthropic/maple", "plan", "opus");
        own.write(&serde_json::json!({ "accountsRoot": accounts }).to_string());
        let project = tempfile::tempdir().unwrap();
        let caller = "spawn-yes";
        let held = serde_json::json!({ "permissionMode": "auto" });
        let mine = at("anthropic/maple").to_string_lossy().into_owned();
        register(caller, Provider::Claude, &project.path().to_string_lossy(), &mine, None, true, held);
        let go = |account: serde_json::Value, granted: Option<&Asked>| {
            let params: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "go", "account": account })).unwrap();
            spawn_through(caller, params, None, granted, |_, _, _, _| Ok(Default::default()))
        };
        let asked = |account: serde_json::Value, granted: Option<&Asked>| match go(account, granted) {
            Err(Stopped::Operator(asked)) => *asked,
            Err(Stopped::Refused(why)) => panic!("{why}"),
            Ok(made) => panic!("{} started", made.id),
        };
        let refused = |account: serde_json::Value, granted: &Asked| match go(account, Some(granted)) {
            Err(Stopped::Refused(why)) => why,
            Err(Stopped::Operator(_)) => panic!("asked again"),
            Ok(made) => panic!("{} started on {}", made.id, made.taken.account),
        };
        let list = serde_json::json!(["orchid", "maple"]);
        let yes = asked(list.clone(), None);
        assert_eq!((yes.account.as_str(), yes.model.as_str()), ("orchid", "opus"));
        // Its usage has filled up since: the list would come to the other one.
        let full = serde_json::json!({ "limits": [{ "label": "5 h", "usedPct": 99.0 }] });
        reg().lock().unwrap().usage.insert("claude/orchid".into(), full);
        let Ok(made) = go(list.clone(), Some(&yes)) else { panic!("it is what they allowed") };
        reg().lock().unwrap().usage.remove("claude/orchid");
        assert_eq!((made.taken.account.as_str(), &made.account_choice), ("orchid", &yes.choice));
        forget(&made.id);
        // Another model needs another yes, and one held by now is not the one shown.
        runs("anthropic/orchid", "bypassPermissions", "sonnet");
        let now = asked(list.clone(), Some(&yes));
        assert_eq!(yes.changes(&now), ["its model was opus and is sonnet now"]);
        runs("anthropic/orchid", "plan", "opus");
        let why = refused(list.clone(), &yes);
        assert!(why.contains(NO_LONGER) && why.contains("needs no yes"), "{why}");
        // Who answers what Codex asks.
        let config = at("openai/pine").join("config.toml");
        std::fs::write(&config, "sandbox_mode = \"danger-full-access\"\n").unwrap();
        let open = asked("pine".into(), None);
        assert!(open.need.child.words.contains("approvals_reviewer user"), "{}", open.need.child.words);
        std::fs::write(&config, "sandbox_mode = \"danger-full-access\"\napprovals_reviewer = \"auto_review\"\n").unwrap();
        assert!(asked("pine".into(), Some(&open)).need.child.words.contains("approvals_reviewer auto_review"));
        // One of its name in another root, and none.
        let elsewhere = own.dir.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("anthropic/orchid")).unwrap();
        std::fs::write(elsewhere.join("anthropic/orchid/settings.json"), r#"{"permissions": {"defaultMode": "bypassPermissions"}}"#)
            .unwrap();
        own.write(&serde_json::json!({ "accountsRoot": elsewhere }).to_string());
        let why = refused(list, &yes);
        assert!(why.contains(NO_LONGER) && why.contains("in another folder"), "{why}");
        let why = refused("pine".into(), &open);
        assert!(why.contains(NO_LONGER) && why.contains("\"pine\""), "{why}");
        forget(caller);
    }

    /// The call has returned and the chat's CLI was started again: a yes makes
    /// the helper it was asked for, one, and a notice names it.
    #[test]
    fn a_spawn_allowed_after_its_call_returned_makes_one_helper() {
        let _alone = crate::agents::stops_for_test();
        use crate::agents::operator::{open_for_test, operator_says};
        use crate::settings::OwnSettings;
        let own = OwnSettings::new("spawn-late", None);
        let accounts = own.dir.join("accounts");
        let mine = accounts.join("anthropic").join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        own.write(&serde_json::json!({ "accountsRoot": accounts }).to_string());
        let project = tempfile::tempdir().unwrap();
        let caller = "spawn-late";
        let starts = || {
            let mode = serde_json::json!({ "permissionMode": "auto" });
            register(caller, Provider::Claude, &project.path().to_string_lossy(), &mine.to_string_lossy(), None, true, mode);
        };
        starts();
        let calling = crate::agents::calling(caller);
        let params = serde_json::json!({ "prompt": "fix the build", "name": "builder", "permissionMode": "bypassPermissions" });
        let params: SpawnParams = serde_json::from_value(params).unwrap();
        late::QUICK_FOR_TEST.set(std::time::Duration::from_millis(30));
        let asked = spawn_asking_on(caller, params, &crate::mcp::Call::new(), |_, _, _, _| Ok(Default::default())).unwrap();
        late::QUICK_FOR_TEST.set(late::QUICK);
        assert_eq!(asked["status"], "asked", "{asked}");
        drop(calling);
        starts();
        let made = || {
            let r = reg().lock().unwrap();
            r.known.iter().filter(|(_, k)| k.parent.as_deref() == Some(caller)).map(|(id, _)| id.clone()).collect::<Vec<_>>()
        };
        assert!(made().is_empty(), "nothing before the yes");
        operator_says(caller, true).join().unwrap();
        let line = (0..2000).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            crate::agents::news_for(caller).pop()
        });
        let (line, helpers) = (line.expect("a notice"), made());
        assert_eq!(helpers.len(), 1, "{line}");
        assert!(line.starts_with(r#"Your tonarius_session_spawn "builder": the user allowed it, and Tonarius has done it."#), "{line}");
        assert!(line.contains(&helpers[0]), "{line}");
        assert!(open_for_test(caller).is_empty());
        late::forget_news_for_test(caller);
        forget(&helpers[0]);
        forget(caller);
    }

    #[test]
    fn a_spawn_result_distinguishes_an_uninspected_hook_path_from_no_skips() {
        let report = crate::codex::project_hooks::for_run("", "relative", None, true);
        let skipped = crate::codex::project_hooks::Skipped { project: report.skipped, library: Vec::new() };
        let spawned = Spawned { id: "helper".into(), same_folder: 0, taken: Taken::default(), account_choice: None, skipped };
        assert!(serde_json::json!(spawned)["skippedProjectHooks"].as_array().unwrap().contains(&serde_json::json!({
            "reason": "hooks not inspected: working directory: a path is not a plain local absolute path"
        })));
    }

    #[test]
    fn the_places_a_person_sets_are_held_to_their_range() {
        assert_eq!(HELPERS_DEFAULT, crate::settings::Settings::default().max_helpers);
        assert!(HELPERS_RANGE.contains(&HELPERS_DEFAULT));
        let read: crate::settings::Settings = serde_json::from_str(r#"{"maxHelpers": 0}"#).unwrap();
        assert_eq!(read.max_helpers.clamp(*HELPERS_RANGE.start(), *HELPERS_RANGE.end()), 1, "never none");
        let read: crate::settings::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(read.max_helpers, 32, "a file that never set it");
        let guide = include_str!("../../tonarius_guide.md");
        assert!(guide.contains(&format!("({HELPERS_DEFAULT} unless changed)")), "tonarius_guide.md gives another number of places");
        assert_eq!(HELPERS_RANGE, 1..=64);
        // Keys there is no setting for are passed over.
        let read: crate::settings::Settings =
            serde_json::from_str(r#"{"helperMode": "account", "helpersAboveCaller": true, "maxHelpers": 3}"#).unwrap();
        assert_eq!(read.max_helpers, 3);
        // One set past the default by hand keeps its number; one past 64 is held to it.
        let held = |file: &str| {
            let read: crate::settings::Settings = serde_json::from_str(file).unwrap();
            read.max_helpers.clamp(*HELPERS_RANGE.start(), *HELPERS_RANGE.end())
        };
        assert_eq!(held(r#"{"maxHelpers": 40}"#), 40);
        assert_eq!(held(r#"{"maxHelpers": 64}"#), 64);
        assert_eq!(held(r#"{"maxHelpers": 500}"#), 64);
    }

    /// A spawn that stops for the operator goes on with their yes alone, and
    /// only as what the yes was to.
    #[test]
    fn a_spawn_the_operator_must_let_goes_on_with_their_yes_alone() {
        let _alone = crate::agents::stops_for_test();
        use crate::agents::authority::Mode;
        use crate::agents::operator::{open_for_test, operator_says, OPERATOR_WAIT, WAIT_FOR_TEST};
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let caller = "ts-held";
        register(caller, Provider::Codex, "C:\\p", "C:\\acc", None, true, serde_json::json!({ "approval": "on-request" }));
        let mode = |words: &str, from: &str| Mode { words: words.into(), from: from.into() };
        let asked = |account: &str| {
            let need = Need {
                child: mode("permissionMode bypassPermissions", "/acc/settings.json"),
                parent: mode("approval_policy on-request, sandbox_mode workspace-write", "named when the chat was started"),
            };
            let (account, account_path) = (account.to_string(), "/acc".to_string());
            let (model, effort) = ("opus".to_string(), "high".to_string());
            Asked { need, provider: Provider::Claude, account, account_path, folder: "/p".into(), model, effort, choice: None }
        };
        let params = SpawnParams {
            prompt: "fix the build".into(),
            connectors: Some(true),
            tools: Some(true),
            agent: Some("checker".into()),
            ..Default::default()
        };
        let _calling = crate::agents::calling(caller);
        let runs = Arc::new(AtomicUsize::new(0));
        // The spawn comes to `accounts` in turn, and starts where the yes fits.
        let go = |accounts: [&str; 2], canceled: bool| {
            runs.store(0, SeqCst);
            let (first, now, params, runs) = (asked(accounts[0]), asked(accounts[1]), params.clone(), runs.clone());
            let call = crate::mcp::Call::new();
            if canceled {
                call.cancel();
            }
            let work = move |ticket: &Ticket| {
                let made = once_allowed(ticket, caller, params, &first, |params, granted| {
                    runs.fetch_add(1, SeqCst);
                    assert_eq!(params.folder.as_deref(), Some("/p"), "where it was shown to run, wherever its caller is now");
                    if granted == Some(&now) {
                        return Err(Stopped::Refused("started".into()));
                    }
                    Err(Stopped::Operator(Box::new(now)))
                });
                made.map(|made| serde_json::json!(made))
            };
            late::run(caller, asking(&SpawnParams::default(), "one"), &call, work).unwrap_err()
        };

        let said = operator_says(caller, true);
        assert_eq!(go(["one", "one"], false), "started");
        let shown = said.join().unwrap();
        assert_eq!((&shown["kind"], &shown["session"]["id"]), (&serde_json::json!("spawn"), &serde_json::json!(caller)));
        for (key, value) in [
            ("asks", "permissionMode bypassPermissions"),
            ("from", "/acc/settings.json"),
            ("account", "one"),
            ("folder", "/p"),
            ("provider", "claude"),
        ] {
            assert_eq!(shown[key], value, "{shown}");
        }
        let covered = |name: &str| {
            let all = shown["details"].as_array().unwrap();
            all.iter().find(|d| d["name"] == name).unwrap_or_else(|| panic!("no {name}: {shown}"))["value"].as_str().unwrap().to_string()
        };
        assert_eq!((covered("prompt").as_str(), covered("agent")), ("fix the build", format!("checker: {}", taken::AGENT_MAY)));
        assert_eq!(covered("model"), "opus, effort high");
        assert!(covered("connectors").starts_with("yes") && covered("tools").starts_with("yes"), "{shown}");

        let said = operator_says(caller, false);
        let why = go(["one", "one"], false);
        said.join().unwrap();
        assert_eq!(runs.load(SeqCst), 0, "a no starts nothing");
        for part in [
            "the operator denied it",
            "permissionMode bypassPermissions (/acc/settings.json)",
            "approval_policy on-request, sandbox_mode workspace-write (named when the chat was started)",
            "Name a mode in the spawn, permissionMode auto",
        ] {
            assert!(why.contains(part), "{why}");
        }

        WAIT_FOR_TEST.set(std::time::Duration::from_millis(30));
        assert!(go(["one", "one"], false).contains("did not answer in time"));
        WAIT_FOR_TEST.set(OPERATOR_WAIT);
        assert_eq!(runs.load(SeqCst), 0, "no answer starts nothing");

        // What it comes to has changed by the time they answer.
        let said = operator_says(caller, true);
        let why = go(["one", "two"], false);
        assert!(why.contains(NO_LONGER) && why.contains("its account was \"one\" (claude) and is \"two\" (claude) now"), "{why}");
        assert!(why.contains("Spawn it again") && !why.contains("Name a mode"), "another mode is no way out: {why}");
        said.join().unwrap();

        assert!(go(["one", "one"], true).contains("withdrawn"), "its call was given up on");
        assert!(open_for_test(caller).is_empty());
        forget(caller);
    }

    /// With the settings never read, which accounts are closed to agents is not
    /// known: a lead and a helper are refused on any, none is listed, and
    /// text for a helper is not taken. Once they read, the closed one stays so.
    #[test]
    fn unread_settings_refuse_a_spawn_and_list_no_account() {
        use crate::agents::list::account_list;
        use crate::settings::{OwnSettings, UNREAD};
        let own = OwnSettings::new("spawns", Some(OwnSettings::CUT));
        let (caller, helper) = ("unread-top", "unread-helper");
        register(caller, Provider::Claude, "C:\\p", "C:\\acc", None, true, serde_json::json!({}));
        register(helper, Provider::Claude, "C:\\p", "C:\\acc", Some(caller), false, serde_json::json!({}));
        crate::background::idle_for_test(helper, Provider::Claude, 1, false);
        let named = |why: &str| assert!(why.starts_with(UNREAD) && why.contains("settings.json"), "{why}");
        for provider in [Provider::Claude, Provider::Codex] {
            for tools in [true, false] {
                for account in [None, Some("closed")] {
                    let params: SpawnParams = serde_json::from_value(serde_json::json!({
                        "prompt": "go", "provider": provider.as_str(), "tools": tools, "account": account,
                    }))
                    .unwrap();
                    named(&spawn(caller, params).err().unwrap());
                }
            }
        }
        named(&allowed_account_dirs().err().unwrap());
        named(&account_list(None).err().unwrap());
        named(&crate::agents::send(caller, helper, "go on", false, None, true).err().unwrap());

        for name in ["open", "closed"] {
            std::fs::create_dir_all(own.dir.join("accounts/anthropic").join(name)).unwrap();
        }
        own.write(&serde_json::json!({ "accountsRoot": own.dir.join("accounts"), "agentBlockedAccounts": ["claude/closed"] }).to_string());
        let listed: Vec<_> = account_list(None).unwrap().into_iter().map(|a| a.name).collect();
        assert_eq!(listed, ["open"]);
        crate::background::gone_for_test(helper);
        forget(helper);
        forget(caller);
    }

    /// A spawn takes a place on its caller's line as it is taken on, counted
    /// in the hold helper turns are claimed under with the helpers at work and
    /// the turns waiting there, and is refused past them, told what takes the
    /// places and how to free one. Helpers between turns take none, and each
    /// session counts once.
    #[test]
    fn a_spawn_is_refused_past_the_places_its_line_has_at_work() {
        let one = |id: &str, parent: &str, at_work: bool| {
            register(id, Provider::Claude, "C:\\p", "C:\\acc", Some(parent), false, serde_json::json!({}));
            crate::background::idle_for_test(id, Provider::Claude, 1, false);
            crate::background::set_parent_for_test(id, Some(parent.to_string()));
            if at_work {
                crate::background::in_turn_for_test(id);
            }
        };
        register("sp-top", Provider::Claude, "C:\\p", "C:\\acc", None, true, serde_json::json!({}));
        let most = max_descendants();
        one("sp-lead", "sp-top", true);
        let busy: Vec<String> = (0..most - 3).map(|i| format!("sp-busy-{i:02}")).collect();
        for id in &busy {
            one(id, "sp-lead", true);
        }
        // As many again between turns: none of them takes a place.
        let idle: Vec<String> = (0..most).map(|i| format!("sp-idle-{i:02}")).collect();
        for id in &idle {
            one(id, "sp-top", false);
        }
        assert_eq!(places("sp-top"), Places { in_use: most - 2, of: most, under_you: most - 2, waiting: 0 });
        assert_eq!(places("sp-lead").under_you, most - 3, "its own");

        let params: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "go" })).unwrap();
        let begin = |caller: &str| SpawnUnderWay::begin(caller, &params, "C:\\acc", None, None);
        let first = begin("sp-lead").unwrap();
        let second = begin("sp-top").unwrap();
        assert_eq!(places("sp-top").in_use, most, "a spawn under way, counted once");
        assert_eq!(places("sp-lead").under_you, most - 2, "its own spawn too");
        let e = begin("sp-top").err().unwrap();
        assert!(e.contains(&format!("all {most} places under you are taken")) && e.contains("sp-busy-00"), "{e}");
        assert!(e.contains("2 spawn(s) under way") && e.contains("between turns takes none") && e.contains("tonarius_session_wait"), "{e}");
        // Below the top it hears its own, and that its top chat is told.
        let e = begin("sp-lead").err().unwrap();
        assert!(e.contains("yours at work: sp-busy-00") && e.contains("sp-top, at the top of your line, is told"), "{e}");
        assert_eq!(reg().lock().unwrap().places_refused["sp-top"].who, ["sp-lead"]);

        // Text for an idle helper is taken, and waits for a place.
        assert_eq!(crate::background::send("sp-idle-00", "go on", Some("sp-top")), Ok(crate::background::Placed::Waits));
        // A spawn gone frees its place; the turn waiting is ahead of a new one.
        drop(first);
        assert_eq!(places("sp-top"), Places { in_use: most - 1, of: most, under_you: most - 1, waiting: 1 });
        let e = begin("sp-top").err().unwrap();
        assert!(e.contains("1 turn(s) waiting for a place"), "{e}");

        drop(second);
        reg().lock().unwrap().places_refused.remove("sp-top");
        for id in busy.iter().chain(&idle).map(String::as_str).chain(["sp-lead", "sp-top"]) {
            crate::background::gone_for_test(id);
            forget(id);
        }
    }

    #[test]
    fn a_session_starting_for_a_spawn_given_up_on_is_refused_so_what_was_said_stays_true() {
        let params: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "go" })).unwrap();
        let under_way = SpawnUnderWay::begin("gu-caller", &params, "C:\\acc\\anthropic\\one", None, None).unwrap();
        reg().lock().unwrap().spawns.get_mut(&under_way.0).unwrap().settled = true;
        register("gu-late", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("gu-caller"), false, serde_json::json!({}));
        assert!(spawn_is(under_way.0, "gu-late").is_err(), "it does not start");
        assert!(!reg().lock().unwrap().known.contains_key("gu-late"), "and leaves nothing behind");
        assert!(!reg().lock().unwrap().tasks.contains_key("gu-late"));
        // A request nothing stands for any more is refused the same.
        register("gu-none", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("gu-caller"), false, serde_json::json!({}));
        assert!(spawn_is(1, "gu-none").is_err());
    }

    #[test]
    fn constraints_add_to_the_callers_and_none_is_ever_taken_off() {
        let one = |from: &str, text: &str| Constraint { from: from.into(), text: text.into() };
        // A chat of the person's carries none: the first spawn's are the chain.
        let lead = constraints_for("chat", Vec::new(), Some("  Touch nothing in src/.\n")).unwrap();
        assert_eq!(lead, [one("chat", "Touch nothing in src/.")]);
        // Its helper inherits them whole, its own after them.
        let helper = constraints_for("lead", lead.clone(), Some("No network.")).unwrap();
        assert_eq!(helper, [one("chat", "Touch nothing in src/."), one("lead", "No network.")]);
        // A spawn that adds nothing passes them on as they are; none it asks for removes any.
        assert_eq!(constraints_for("lead", lead.clone(), None).unwrap(), lead);
        assert_eq!(constraints_for("lead", lead.clone(), Some("  ")).unwrap(), lead);
        // Kept as the registry keeps them, and read back from there by a spawn of its own.
        let settings = serde_json::json!({ "model": "x", "constraints": helper });
        assert_eq!(constraints_of(&settings), helper);
        assert!(constraints_of(&serde_json::json!({})).is_empty(), "a session without any");
        assert!(constraints_of(&serde_json::json!({ "constraints": "loose text" })).is_empty(), "none it cannot read");
    }

    #[test]
    fn constraints_are_plain_text_within_their_caps() {
        assert!(constraints_for("c", Vec::new(), Some("ok\x1b[201~")).unwrap_err().contains("control character"));
        assert!(constraints_for("c", Vec::new(), Some("line one\nline two\ttabbed")).is_ok(), "lines and tabs are text");
        let big = "a".repeat(CONSTRAINT_MAX + 1);
        assert!(constraints_for("c", Vec::new(), Some(&big)).unwrap_err().contains("one spawn may add"));
        let full: Vec<Constraint> = (0..4).map(|i| Constraint { from: format!("s{i}"), text: "a".repeat(CONSTRAINT_MAX) }).collect();
        assert!(constraints_for("c", full.clone(), None).is_ok(), "16 KB in all is the most");
        assert!(constraints_for("c", full, Some("one more")).unwrap_err().contains("a chain may hold"));
    }

    #[test]
    fn a_callers_constraints_reach_its_helper_and_the_person_taking_it_over_drops_them() {
        let chain = vec![Constraint { from: "ct-top".into(), text: "No network.".into() }];
        register("ct-lead", Provider::Claude, "C:\\p", "C:\\acc", Some("ct-top"), true, serde_json::json!({ "constraints": chain }));
        let carried = constraints_of(&crate::agents::registry::settings_of("ct-lead"));
        assert_eq!(carried, chain, "what a spawn of its own starts from");
        // Registered again at its next start, as every turn's does: kept.
        register("ct-lead", Provider::Claude, "C:\\p", "C:\\acc", Some("ct-top"), true, serde_json::json!({}));
        assert_eq!(constraints_of(&crate::agents::registry::settings_of("ct-lead")), chain);
        // The person opens it as their own chat: a chat of the person's carries none.
        crate::agents::take_over("ct-lead", || None).unwrap();
        assert!(constraints_of(&crate::agents::registry::settings_of("ct-lead")).is_empty());
        forget("ct-lead");
    }

    #[test]
    fn a_spawn_record_reads_with_and_without_constraints() {
        let p: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "go" })).unwrap();
        assert_eq!(p.constraints, None);
        let p: SpawnParams = serde_json::from_value(serde_json::json!({ "prompt": "go", "constraints": "No network." })).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap()["constraints"], "No network.", "kept with a spawn under way");
        let spec: crate::background::Spec = serde_json::from_value(serde_json::json!({
            "provider": "claude", "accountPath": "a", "folder": "f", "model": null, "effort": "low",
            "mode": "default", "tools": true
        }))
        .unwrap();
        assert!(spec.constraints.is_empty() && spec.tools, "with none, a lead all the same");
    }

    #[test]
    fn a_spawns_prompt_is_plain_text_before_anything_else() {
        let p = SpawnParams { prompt: "go\x1b[201~\ry".into(), ..Default::default() };
        assert!(spawn("nobody", p).err().unwrap().contains("control character"));
    }
}
