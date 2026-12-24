//! The box for setting agents up: Enable MCP and Install Skill for each.

use super::{Command, Shell, TEXT, Target};
use crate::connect::{AGENTS, Agent};
use crate::layout::Rect;
use crate::paint::Painter;

const SMALL: f32 = 11.0;

/// What is so for one agent.
#[derive(Clone, Copy, Debug, Default)]
struct State {
    found: bool,
    connected: bool,
    skill: bool,
}

pub(super) struct Connect {
    states: Vec<State>,
    /// What last happened, and whether it went wrong.
    said: Option<(String, bool)>,
}

impl Shell {
    pub(super) fn open_connect(&mut self) {
        self.close_popup(false);
        (self.menu, self.picture, self.link_tip) = (None, None, None);
        self.connect = Some(Connect { states: self.agent_states(), said: None });
    }

    pub(super) fn close_connect(&mut self) {
        self.connect = None;
    }

    /// Is a box up, so that nothing else should take input?
    pub fn boxed(&self) -> bool {
        self.connect.is_some() || self.asks_about_files()
    }

    fn agent_states(&self) -> Vec<State> {
        let state = |agent| match &self.agent_places {
            Some(places) => State {
                found: places.found(agent),
                connected: places.connected(agent),
                skill: places.has_skill(agent),
            },
            None => State::default(),
        };
        AGENTS.into_iter().map(state).collect()
    }

    fn say(&mut self, words: String, wrong: bool) {
        let states = self.agent_states();
        if let Some(connect) = &mut self.connect {
            (connect.states, connect.said) = (states, Some((words, wrong)));
        }
    }

    /// Add the server to an agent's settings, and allow agents from now on.
    pub(super) fn enable_mcp(&mut self, agent: Agent) {
        let Some(places) = &self.agent_places else { return };
        match places.connect(agent) {
            Ok(()) => {
                if !self.settings.agents {
                    self.settings.agents = true;
                    self.settings.save();
                }
                let name = agent.name();
                self.say(format!("{name} is set up. Restart it to pick this up."), false);
            }
            Err(error) => {
                let words = format!("{error} Use Copy Setup and add it by hand.");
                self.say(words, true);
            }
        }
    }

    pub(super) fn install_skill(&mut self, agent: Agent) {
        let Some(places) = &self.agent_places else { return };
        match places.install_skill(agent) {
            Ok(path) => self.say(format!("Skill installed in {}", path.display()), false),
            Err(error) => self.say(format!("Could not install the skill. {error}"), true),
        }
    }

    /// Guidance for what only the user can do, once the file is saved.
    pub fn skill_saved(&mut self) {
        let words = "Saved. In the Claude app, upload the .zip under Customize > Skills (or \
                     Plugins > Add). For other agents, use the .md as instructions.";
        self.say(words.into(), false);
    }

    pub fn setup_copied(&mut self) {
        let words = "Copied. Paste it into your agent's MCP settings.";
        self.say(words.into(), false);
    }

    pub(super) fn draw_connect(&mut self, painter: &mut Painter) {
        let Some(connect) = &self.connect else { return };
        let states = connect.states.clone();
        let said = connect.said.clone();
        let theme = self.ui.theme;
        // Everything behind is out of reach.
        let window = Rect { x: 0.0, y: 0.0, w: self.width, h: self.height };
        self.hot.push((window, Target::CloseConnect));

        let (pad, row) = (self.px(18.0), self.px(36.0));
        let w = self.px(580.0).min(self.width - self.px(16.0));
        let h = self.px(200.0) + row * AGENTS.len() as f32;
        let x = ((self.width - w) / 2.0).round();
        let y = ((self.height - h) / 2.0).max(self.px(4.0)).round();
        let area = Rect { x, y, w, h };
        self.framed(painter, area);
        self.hot.push((area, Target::Nothing));
        let inside = w - 2.0 * pad;

        let mut top = y + self.px(8.0);
        let line = Rect { x: x + pad, y: top, w: inside, h: self.px(30.0) };
        self.label(painter, "Connect an agent", line.x, line, false);
        let close = Rect {
            x: x + w - pad - self.px(20.0),
            y: top + self.px(4.0),
            w: self.px(22.0),
            h: self.px(22.0),
        };
        self.button(painter, close, Target::CloseConnect, false);
        let (cx, cy, r) = (close.x + close.w / 2.0, close.y + close.h / 2.0, self.px(4.0));
        super::cross(painter, cx, cy, r, self.ui.scale, theme);
        top += self.px(36.0);

        let allowed = self.settings.agents;
        let line = Rect { x: x + pad, y: top, w: inside, h: self.px(28.0) };
        let words = if allowed {
            "Agents are allowed whenever MarkDown is open."
        } else {
            "Agents are not allowed to reach your documents."
        };
        self.label(painter, words, line.x, line, true);
        let toggle = if allowed { "Turn Off" } else { "Turn On" };
        let place = Rect { x: x + w - pad - self.px(84.0), w: self.px(84.0), ..line };
        self.push_button(painter, toggle, place, Target::Tool(Command::Agents));
        top += self.px(38.0);

        let button = self.px(96.0);
        for (agent, state) in AGENTS.into_iter().zip(states) {
            painter.fill(Rect { x: x + pad, y: top, w: inside, h: self.px(1.0) }, theme.border);
            let line = Rect { x: x + pad, y: top, w: inside, h: row };
            self.label(painter, agent.name(), line.x, line, false);
            let status = match (state.connected, state.skill, state.found) {
                (true, true, _) => "MCP + skill",
                (true, false, _) => "MCP on",
                (false, true, _) => "Skill added",
                (false, false, true) => "Found",
                (false, false, false) => "Not found",
            };
            let at = x + pad + self.px(130.0);
            self.label(painter, status, at, line, !state.connected);
            // In one column, clear of the longest thing that can be said.
            self.info_mark(painter, agent, at + self.px(88.0), line);
            let size = Rect { y: top + self.px(6.0), h: row - self.px(12.0), w: button, ..line };
            let skill = Rect { x: x + w - pad - button, ..size };
            let mcp = Rect { x: skill.x - button - self.px(8.0), ..size };
            self.push_button(painter, "Enable MCP", mcp, Target::EnableMcp(agent));
            let words = if agent.takes_skill_by_hand() { "Save Skill…" } else { "Install Skill" };
            let target = if agent.takes_skill_by_hand() {
                Target::SaveSkill(Some(agent))
            } else {
                Target::InstallSkill(agent)
            };
            self.push_button(painter, words, skill, target);
            top += row;
        }
        painter.fill(Rect { x: x + pad, y: top, w: inside, h: self.px(1.0) }, theme.border);
        top += self.px(8.0);

        if let Some((words, wrong)) = said {
            let color = if wrong { theme.code.removed } else { theme.text };
            let text = self.ui.paragraph(&words, SMALL, color, inside);
            let room = Rect { x: x + pad, y: top, w: inside, h: self.px(40.0) };
            painter.clip(room, |painter| painter.text(&text, room.x, room.y, color));
        }
        top += self.px(46.0);

        let other = Rect { x: x + pad, y: top, w: inside, h: self.px(24.0) };
        self.label(painter, "Another agent?", other.x, other, true);
        let save = Rect { x: x + w - pad - button, w: button, ..other };
        let copy = Rect { x: save.x - button - self.px(8.0), ..save };
        self.push_button(painter, "Copy Setup", copy, Target::Tool(Command::CopySetup));
        self.push_button(painter, "Save Skill…", save, Target::SaveSkill(None));
        if let Some(Target::AgentInfo(agent)) = self.hover {
            self.draw_agent_info(painter, agent);
        }
    }

    /// A small "i" to rest the mouse on.
    fn info_mark(&mut self, painter: &mut Painter, agent: Agent, x: f32, line: Rect) {
        let theme = self.ui.theme;
        let size = self.px(14.0).round();
        let area = Rect { x: x.round(), y: (line.y + (line.h - size) / 2.0).round(), w: size, h: size };
        let target = Target::AgentInfo(agent);
        let color = if self.hover == Some(target) { theme.link } else { theme.muted };
        let thick = self.px(1.0);
        let inner = Rect {
            x: area.x + thick,
            y: area.y + thick,
            w: area.w - 2.0 * thick,
            h: area.h - 2.0 * thick,
        };
        painter.rounded(area, size / 2.0, color);
        painter.rounded(inner, inner.w / 2.0, theme.background);
        let letter = self.ui.label("i", 9.5, color);
        let x = area.x + (area.w - letter.width()) / 2.0;
        let y = area.y + (area.h - letter.height()) / 2.0;
        painter.text(&letter, x.round(), y.round(), color);
        self.hot.push((area, target));
    }

    /// What the agent is, and why it is thought to be here.
    fn draw_agent_info(&mut self, painter: &mut Painter, agent: Agent) {
        let Some(places) = &self.agent_places else { return };
        let signs: Vec<String> = places
            .signs(agent)
            .iter()
            .map(|(what, path)| format!("{what}: {}", places.short(path)))
            .collect();
        let target = Some(Target::AgentInfo(agent));
        let mark = self.hot.iter().rfind(|(_, t)| Some(*t) == target).map(|(r, _)| *r);
        let Some(mark) = mark else { return };
        let found = match signs.is_empty() {
            true => "Nothing of it was found on this computer.".to_owned(),
            false => format!("Found because of:\n{}", signs.join("\n")),
        };

        let theme = self.ui.theme;
        let (pad, gap) = (self.px(10.0), self.px(8.0));
        let inside = self.px(360.0).min(self.width - self.px(16.0) - 2.0 * pad);
        let about = self.ui.paragraph(agent.about(), SMALL, theme.text, inside);
        let found = self.ui.paragraph(&found, SMALL, theme.muted, inside);
        let w = inside + 2.0 * pad;
        let h = (about.height() + gap + found.height() + 2.0 * pad).ceil();
        let x = mark.x.min(self.width - w - self.px(8.0)).max(self.px(8.0)).round();
        let below = mark.y + mark.h + self.px(6.0);
        let y = if below + h > self.height { mark.y - h - self.px(6.0) } else { below };
        let tip = Rect { x, y: y.round(), w, h };
        self.framed(painter, tip);
        painter.text(&about, x + pad, tip.y + pad, theme.text);
        let under = (tip.y + pad + about.height() + gap).round();
        painter.text(&found, x + pad, under, theme.muted);
    }

    pub(super) fn push_button(&mut self, painter: &mut Painter, words: &str, area: Rect, target: Target) {
        let theme = self.ui.theme;
        let thick = self.px(1.0);
        painter.rounded(area, self.px(5.0), theme.border);
        let inner = Rect {
            x: area.x + thick,
            y: area.y + thick,
            w: area.w - 2.0 * thick,
            h: area.h - 2.0 * thick,
        };
        let hovered = self.hover == Some(target);
        let fill = if hovered { theme.active } else { theme.background };
        painter.rounded(inner, self.px(4.0), fill);
        self.hot.push((area, target));
        let label = self.ui.label(words, TEXT.min(SMALL + 1.0), theme.text);
        let x = area.x + (area.w - label.width()) / 2.0;
        let y = area.y + (area.h - label.height()) / 2.0;
        painter.text(&label, x.round(), y.round(), theme.text);
    }
}
