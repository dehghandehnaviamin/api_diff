use crate::diff::Severity;
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// Theme of the HTML report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SeverityStyle {
    pub fg: &'static str,
    pub bg: &'static str,
    pub badge: &'static str,
}

pub fn severity_style(severity: Severity) -> SeverityStyle {
    match severity {
        Severity::Breaking => SeverityStyle {
            fg: "#ff6b6b",
            bg: "rgba(255,107,107,0.12)",
            badge: "breaking",
        },
        Severity::LikelyBreaking => SeverityStyle {
            fg: "#ffa94d",
            bg: "rgba(255,169,77,0.12)",
            badge: "likely-breaking",
        },
        Severity::Warning => SeverityStyle {
            fg: "#ffd43b",
            bg: "rgba(255,212,59,0.12)",
            badge: "warning",
        },
        Severity::Safe => SeverityStyle {
            fg: "#51cf66",
            bg: "rgba(81,207,102,0.12)",
            badge: "safe",
        },
        Severity::Information => SeverityStyle {
            fg: "#74c0fc",
            bg: "rgba(116,192,252,0.12)",
            badge: "information",
        },
    }
}

pub mod terminal {
    use crate::diff::Severity;
    use ratatui::style::{Color, Modifier, Style};

    pub fn severity_style(severity: Severity) -> Style {
        match severity {
            Severity::Breaking => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            Severity::LikelyBreaking => Style::default()
                .fg(Color::Rgb(255, 169, 77))
                .add_modifier(Modifier::BOLD),
            Severity::Warning => Style::default().fg(Color::Yellow),
            Severity::Safe => Style::default().fg(Color::Green),
            Severity::Information => Style::default().fg(Color::Cyan),
        }
    }

    pub fn accent() -> Style {
        Style::default().fg(Color::Rgb(124, 92, 255))
    }

    pub fn muted() -> Style {
        Style::default().fg(Color::DarkGray)
    }
}
