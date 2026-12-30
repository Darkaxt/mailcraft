// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fork's part of the Rules dialog: the rules of one destination in their complete order, the
//! conditions only this computer's rules have, and what Preview and Check conflicts found.

use super::*;
use mailcraft_model::{RuleField, RuleText};

/// The place of `rule` in the complete order for the mail of `account`, rules hidden by a
/// destination filter included, and the rules it changes places with when it moves up or down
/// (`rules.move`: those for the same mail, kept in the same place).
pub(super) fn rule_order<'a>(mailbox: &'a Mailbox, rule: &Rule, account: Id) -> (usize, Option<&'a Rule>, Option<&'a Rule>) {
    let ordered: Vec<_> = mailbox.rules_in_order(account).into_iter().filter_map(|i| mailbox.rules.get(i)).collect();
    let Some(position) = ordered.iter().position(|r| r.id == rule.id) else { return (0, None, None) };
    let on_server = |r: &Rule| r.account != 0 && r.keep == Keep::Server;
    let same_list = |r: &&Rule| r.account == rule.account && on_server(r) == on_server(rule);
    let previous = ordered.iter().take(position).rev().copied().find(same_list);
    let next = ordered.iter().skip(position + 1).copied().find(same_list);
    (position + 1, previous, next)
}

/// Whether `rule` can go up or down past the rules [`rule_order`] names, as [`steps`] says it of
/// a list shown whole. `account` is the one shown, for a rule for every account's mail.
pub(super) fn steps_among_all(mailbox: &Mailbox, rule: &Rule, account: Id) -> (Step, Step) {
    let (_, previous, next) = rule_order(mailbox, rule, if rule.account == 0 { account } else { rule.account });
    let step = |other: Option<&Rule>| -> Step {
        let around: Vec<Rule> = std::iter::once(rule).chain(other).cloned().collect();
        steps(&around, 0, rule.keep == Keep::Server).1
    };
    (step(previous), step(next))
}

/// Whether an exception of `rule` has exceptions of its own, which the editor can't show.
pub(super) fn nested(rule: &Rule) -> bool {
    rule.conditions.iter().any(|c| matches!(c, Condition::Unless(inner) if inner.iter().any(|c| matches!(c, Condition::Unless(_)))))
}

/// The builder's row for a literal or regular expression of a field.
pub(super) fn of_pattern(text: &RuleText) -> Cond {
    let kind = match text.field {
        RuleField::From => When::From,
        RuleField::To => When::To,
        RuleField::Subject => When::Subject,
        RuleField::Body => When::Body,
        RuleField::OriginalFrom => When::OriginalFrom,
        RuleField::ReceivingAlias => When::ReceivingAlias,
    };
    Cond { kind, text: text.pattern.clone(), advanced: true, regex: text.regex, case_sensitive: text.case_sensitive, ..Default::default() }
}

/// What Check conflicts found of a rule, or Preview (`dry_run`) or a run of what it matches and
/// what went wrong.
pub(super) fn report(ui: &mut Ui, t: Tokens, preview: &Value, dry_run: bool) {
    if preview.get("conflicts").is_some() {
        let confirmed = preview.get("confirmed").and_then(Value::as_u64).unwrap_or(0);
        let potential = preview.get("potential").and_then(Value::as_u64).unwrap_or(0);
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                tl!("Conflicting destinations: {confirmed} confirmed; {potential} potential."),
                &[("confirmed", &confirmed.to_string()), ("potential", &potential.to_string())],
            ))
            .color(t.orange),
        );
        ui.label(tl!("Includes rules for other destination folders. Priority and Stop do not resolve competing destinations. Potential overlaps still require review; matching conflicts leave the message unmoved."));
        if preview.get("competingActions").and_then(Value::as_bool) == Some(true) {
            ui.label(egui::RichText::new(tl!("This rule contains competing Move actions. Use explicit copies if intended.")).color(t.orange));
        }
        if preview.get("unknownServerRules").and_then(Value::as_u64).unwrap_or(0) > 0 {
            ui.label(tl!("Some server rules have unsupported parts; their overlap cannot be checked here."));
        }
        if let Some(conflicts) = preview.get("conflicts").and_then(Value::as_array) {
            for conflict in conflicts {
                let name = conflict.get("name").and_then(Value::as_str).unwrap_or("");
                let id = conflict.get("id").and_then(Value::as_u64).unwrap_or(0);
                let confirmed = conflict.get("certainty").and_then(Value::as_str) == Some("confirmed");
                let certainty = if confirmed { tl!("Confirmed") } else { tl!("Potential") };
                ui.label(format!("{certainty}: {name} (#{id})"));
                if let Some(destinations) = conflict.get("destinations").and_then(Value::as_array) {
                    for destination in destinations {
                        let path = destination.get("path").and_then(Value::as_str).unwrap_or("");
                        let email = destination.get("email").and_then(Value::as_str).unwrap_or("");
                        ui.label(format!("{path} — {email}"));
                    }
                }
            }
        }
        return;
    }
    // (What a run changed is said beside Run Rules Now.)
    if dry_run {
        let count = preview.get("matched").and_then(Value::as_u64).unwrap_or(0);
        ui.label(tln!(count, "{n} message would match. No mail was changed.", "{n} messages would match. No mail was changed."));
    }
    let failed = preview.get("failed").and_then(Value::as_u64).unwrap_or(0);
    if failed > 0 {
        ui.label(egui::RichText::new(tln!(failed, "{n} rule processing problem.", "{n} rule processing problems.")).color(t.orange));
        let conflicting = preview.get("conflictingMessages").and_then(Value::as_u64).unwrap_or(0);
        if conflicting > 0 {
            ui.label(
                egui::RichText::new(tln!(
                    conflicting,
                    "{n} message has competing destinations and was left unmoved.",
                    "{n} messages have competing destinations and were left unmoved."
                ))
                .color(t.orange),
            );
        }
        egui::ScrollArea::vertical().id_salt("rule_failures").max_height(120.0).show(ui, |ui| {
            if let Some(failures) = preview.get("failures").and_then(Value::as_array) {
                for failure in failures {
                    let message = failure.get("message").and_then(Value::as_u64).unwrap_or(0);
                    let completed = failure.get("completedActions").and_then(Value::as_u64).unwrap_or(0);
                    let why = failure.get("error").and_then(Value::as_str).unwrap_or("");
                    ui.label(crate::i18n::fmt(
                        tl!("Message {message}, after {completed} actions: {why}"),
                        &[("message", &message.to_string()), ("completed", &completed.to_string()), ("why", why)],
                    ));
                }
            }
            if preview.get("failureDetailsTruncated").and_then(Value::as_bool) == Some(true) {
                ui.label(tl!("Only the first 100 failure details are shown; the total includes every failure."));
            }
        });
    }
}

impl Cond {
    pub(super) fn as_value(&self, kind: When) -> Value {
        if kind.is_list() {
            let values: Vec<_> = self.text.split('\n').map(|value| if kind == When::FromAny { value } else { value.trim() }).collect();
            return json!({"type": kind.code(), "value": values});
        }
        if self.advanced || self.regex || self.case_sensitive || matches!(kind, When::OriginalFrom | When::ReceivingAlias) {
            let field = match kind {
                When::From => "from",
                When::To => "to",
                When::Subject => "subject",
                When::OriginalFrom => "originalFrom",
                When::ReceivingAlias => "receivingAlias",
                _ => "body",
            };
            json!({"type": "text", "value": {"field": field, "pattern": self.text,
                "regex": self.regex, "caseSensitive": self.case_sensitive}})
        } else {
            json!({"type": kind.code(), "value": self.text})
        }
    }
}

impl RulesForm {
    pub(super) fn listed_rules(&self, mailbox: &Mailbox) -> Vec<Rule> {
        match self.destination {
            Some(folder) => mailbox.rules.iter().filter(|rule| rule.targets(folder)).cloned().collect(),
            // (The rules for every account are listed apart, under All accounts.)
            None => mailbox
                .rules_in_order(self.account)
                .into_iter()
                .filter_map(|i| mailbox.rules.get(i))
                .filter(|r| r.account == self.account)
                .cloned()
                .collect(),
        }
    }
}
