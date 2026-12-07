//! Offline tools adapted from chen2940/Skyward_rapheal R6 (GPL-3.0-or-later).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timers {
    pub now: u64,
    pub clock: String,
    elapsed: u64,
    started: Option<u64>,
    end: Option<u64>,
    remaining: u64,
    pub preset: u64,
}
impl Timers {
    pub fn stopwatch(&self) -> u64 { self.elapsed + self.started.map_or(0, |s| self.now.saturating_sub(s)) }
    pub fn countdown(&self) -> u64 { self.end.map_or(self.remaining, |e| e.saturating_sub(self.now)) }
    pub fn action(&mut self, key: u8) {
        match key {
            0 => if let Some(s) = self.started.take() { self.elapsed += self.now.saturating_sub(s); } else { self.started = Some(self.now); },
            1 => { self.started = None; self.elapsed = 0; },
            2 => if let Some(e) = self.end.take() { self.remaining = e.saturating_sub(self.now); } else { let duration = if self.remaining > 0 { self.remaining } else { self.preset * 1000 }; if duration > 0 { self.end = Some(self.now.saturating_add(duration)); } },
            3 => { self.end = None; self.remaining = 0; },
            4 if self.end.is_none() => { self.preset = (self.preset + 60).min(86400); self.remaining = self.preset * 1000; },
            5 if self.end.is_none() => { self.preset = self.preset.saturating_sub(60); self.remaining = self.preset * 1000; },
            _ => {}
        }
    }
    pub fn tick(&mut self, now: u64) -> bool {
        self.now = self.now.max(now);
        if self.end.is_some_and(|e| self.now >= e) { self.end = None; self.remaining = 0; true } else { false }
    }
}
pub fn duration(ms: u64) -> String { let s = ms / 1000; format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcOp { Add, Subtract, Multiply, Divide }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcKey {
    Digit(u8), Decimal, Add, Subtract, Multiply, Divide, Equals, Clear, Backspace, Percent, Sign,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calculator {
    display: String,
    expression: String,
    accumulator: Option<f64>,
    operator: Option<CalcOp>,
    waiting: bool,
    error: bool,
}

impl Default for Calculator {
    fn default() -> Self { Self { display: "0".into(), expression: String::new(), accumulator: None, operator: None, waiting: false, error: false } }
}

impl Calculator {
    pub fn display(&self) -> &str { &self.display }

    pub fn expression(&self) -> String {
        let Some(operator) = self.operator else { return self.expression.clone() };
        let symbol = match operator { CalcOp::Add => "+", CalcOp::Subtract => "−", CalcOp::Multiply => "×", CalcOp::Divide => "÷" };
        if self.waiting { format!("{} {symbol}", self.expression) } else { format!("{} {symbol} {}", self.expression, self.display) }
    }

    pub fn press(&mut self, key: CalcKey) {
        if self.error && key != CalcKey::Clear { *self = Self::default(); }
        if self.operator.is_none() && matches!(key, CalcKey::Digit(_) | CalcKey::Decimal | CalcKey::Sign | CalcKey::Percent | CalcKey::Backspace) {
            self.expression.clear();
        }
        match key {
            CalcKey::Digit(d) if d < 10 => {
                if self.waiting || self.display == "0" { self.display.clear(); self.waiting = false; }
                if self.display.len() < 18 { self.display.push(char::from(b'0' + d)); }
            }
            CalcKey::Decimal => {
                if self.waiting { self.display = "0".into(); self.waiting = false; }
                if !self.display.contains('.') { self.display.push('.'); }
            }
            CalcKey::Clear => *self = Self::default(),
            CalcKey::Backspace => {
                if !self.waiting {
                    self.display.pop();
                    if self.display.is_empty() || self.display == "-" { self.display = "0".into(); }
                }
            }
            CalcKey::Sign => {
                if self.waiting && self.operator.is_some() { return; }
                if self.display != "0" {
                    if self.display.starts_with('-') { self.display.remove(0); } else { self.display.insert(0, '-'); }
                }
            }
            CalcKey::Percent => {
                if self.waiting && self.operator.is_some() { return; }
                if let Ok(value) = self.display.parse::<f64>() { self.display = format_value(value / 100.0); }
            }
            CalcKey::Add | CalcKey::Subtract | CalcKey::Multiply | CalcKey::Divide => {
                let op = match key { CalcKey::Add => CalcOp::Add, CalcKey::Subtract => CalcOp::Subtract, CalcKey::Multiply => CalcOp::Multiply, CalcKey::Divide => CalcOp::Divide, _ => unreachable!() };
                let value = self.display.parse::<f64>().unwrap_or(0.0);
                if let (Some(left), Some(previous)) = (self.accumulator, self.operator) {
                    if !self.waiting {
                        let expression = self.expression();
                        if let Some(result) = calculate(left, value, previous) {
                            self.display = format_value(result);
                            self.expression = if expression.len() < 160 { format!("({expression})") } else { self.display.clone() };
                            self.accumulator = Some(result);
                        } else {
                            self.expression = expression;
                            self.operator = None;
                            self.display = "错误".into(); self.error = true; return;
                        }
                    }
                } else {
                    self.accumulator = Some(value);
                    self.expression = self.display.clone();
                }
                self.operator = Some(op);
                self.waiting = true;
            }
            CalcKey::Equals => {
                let expression = self.expression();
                if let (Some(left), Some(op)) = (self.accumulator.take(), self.operator.take()) {
                    let right = self.display.parse::<f64>().unwrap_or(0.0);
                    self.expression = if self.waiting { format!("{expression} {} =", self.display) } else { format!("{expression} =") };
                    if let Some(result) = calculate(left, right, op) { self.display = format_value(result); self.waiting = true; }
                    else { self.display = "错误".into(); self.error = true; }
                }
            }
            CalcKey::Digit(_) => {}
        }
    }
}

fn calculate(left: f64, right: f64, op: CalcOp) -> Option<f64> {
    let result = match op { CalcOp::Add => left + right, CalcOp::Subtract => left - right, CalcOp::Multiply => left * right, CalcOp::Divide if right != 0.0 => left / right, CalcOp::Divide => return None };
    result.is_finite().then_some(result)
}

fn format_value(value: f64) -> String {
    if !value.is_finite() { return "错误".into(); }
    let mut text = format!("{value:.10}");
    while text.contains('.') && text.ends_with('0') { text.pop(); }
    if text.ends_with('.') { text.pop(); }
    if text == "-0" { "0".into() } else { text }
}
