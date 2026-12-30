// Implements: CPY-SRS-056

use crate::appearance::Role;
use crate::report::Reporter;
use clap::ValueEnum;
use indicatif::{ProgressBar, ProgressStyle};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// `token` in the terminal color that the configuration names, if it does.
fn configured(token: &str, color: &str) -> Option<String> {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let index = names.iter().position(|name| *name == color)?;
    Some(format!("\x1b[{}m{token}\x1b[0m", 30 + index))
}

#[derive(Debug, Clone)]
pub struct ProgressOptions {
    pub style: ProgressBarStyle,
    pub filled: String,
    pub empty: String,
    pub head: String,
    pub bar_color: String,
    pub message_color: String,
}
impl ProgressOptions {
    pub fn apply(&self, pb: &ProgressBar, total_files: usize, reporter: &Reporter) {
        // Escape codes in the template do not count toward its width.
        let configured =
            |token, color| configured(token, color).filter(|_| reporter.color_stderr());
        let bar = configured("{wide_bar}", &self.bar_color)
            .unwrap_or_else(|| reporter.painted_stderr(Role::Accent, "{wide_bar}"));
        let msg = configured("{msg}", &self.message_color).unwrap_or_else(|| "{msg}".to_string());

        let template = match self.style {
            ProgressBarStyle::Default => {
                format!("{} {{percent}}% {} ETA:{{eta_precise}}", msg, bar)
            }
            ProgressBarStyle::Detailed => format!(
                "{} {} {{percent:>3}}% • {{binary_bytes}}/{{binary_total_bytes}} • \
                 {{binary_bytes_per_sec}} • Elapsed: {{elapsed_precise}} • ETA:{{eta_precise}}",
                msg, bar
            ),
        };

        let chars = format!("{}{}{}", self.filled, self.head, self.empty);

        let style = ProgressStyle::default_bar()
            .template(&template)
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars(&chars);

        pb.set_style(style);

        pb.set_message(match self.style {
            ProgressBarStyle::Detailed => format!("Copying: 0/{} files", total_files),
            _ => "Copying".to_string(),
        });
    }
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
pub enum ProgressBarStyle {
    #[default]
    Default,
    Detailed,
}

impl Default for ProgressOptions {
    fn default() -> Self {
        ProgressOptions {
            style: ProgressBarStyle::Default,
            filled: String::from("█"),
            empty: String::from("░"),
            head: String::from("░"),
            bar_color: String::new(),
            message_color: String::new(),
        }
    }
}

/// Progress for accessible mode: a new line with the percentage, at most once
/// per second and only when it has grown. Nothing is redrawn, because a screen
/// reader would read it again.
#[derive(Debug)]
pub struct SpokenProgress {
    /// Closing the channel ends the thread.
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl SpokenProgress {
    /// The shortest time between two lines.
    pub const INTERVAL: Duration = Duration::from_secs(1);

    /// Call `say` with the percentage of `bar`, which counts but is not drawn,
    /// after each `interval` in which it has grown.
    pub fn start(bar: ProgressBar, interval: Duration, say: impl Fn(u64) + Send + 'static) -> Self {
        let (stop, stopped) = channel();
        let thread = std::thread::spawn(move || {
            let mut last = 0;
            while stopped.recv_timeout(interval) == Err(RecvTimeoutError::Timeout) {
                let percent = percent(bar.position(), bar.length().unwrap_or(0));
                if percent > last {
                    last = percent;
                    say(percent);
                }
            }
        });
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for SpokenProgress {
    /// Wait for the thread, so that no progress follows the final message.
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn percent(position: u64, length: u64) -> u64 {
    // Widened, because a hundred times a large size overflows 64 bits.
    let percent = u128::from(position) * 100 / u128::from(length.max(1));
    u64::try_from(percent).unwrap_or(100).min(100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_progress_only_speaks_when_it_has_grown() {
        // Verifies: CPY-SRS-056
        let bar = ProgressBar::hidden();
        bar.set_length(4);
        let (said, heard) = channel();
        let spoken = SpokenProgress::start(bar.clone(), Duration::from_millis(5), move |percent| {
            said.send(percent).expect("the test listens");
        });
        for expected in [25, 50] {
            bar.inc(1);
            assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(expected));
        }
        // Many intervals without progress.
        std::thread::sleep(Duration::from_millis(100));
        drop(spoken);
        assert_eq!(heard.iter().count(), 0);
    }

    #[test]
    fn percent_stays_in_range() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(7, 5), 100);
        assert_eq!(percent(u64::MAX, u64::MAX), 100);
    }
}
