// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A plan as plain text: what Lighthouse shows, and what the golden plan files hold.

use alloc::format;
use alloc::string::String;

use crate::step::{Confirm, Plan};
use crate::units::human;

impl Plan {
    /// The whole plan as lines of plain English.
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "{}\nDisk: {} ({})\nRusty Bucket gets: {}\n",
            self.setup.title(),
            self.disk_id,
            self.disk_model,
            human(self.rb_bytes)
        );
        match self.confirm {
            Confirm::Click => out.push_str("Confirm: one click\n"),
            Confirm::Warning { erases } => out.push_str(if erases {
                "Confirm: a warning (this erases data), then one click\n"
            } else {
                "Confirm: a warning (this cannot be undone), then one click\n"
            }),
        }
        out.push_str("Steps:\n");
        for (i, s) in self.steps.iter().enumerate() {
            let mark = if s.reversible {
                "can be undone"
            } else {
                "CANNOT be undone"
            };
            out.push_str(&format!("{:>2}. [{mark}] {}\n", i + 1, s.text));
        }
        out
    }
}
