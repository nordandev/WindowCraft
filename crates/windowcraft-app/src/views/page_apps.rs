// Made by Nordan
//! The Applications page.

use super::*;

pub(super) fn applications(app: &App, p: Palette) -> El<'_> {
    let mut sections = Column::new().spacing(16);
    for category in app.catalog.app_categories() {
        if !app.categories.is_empty() && !app.categories.contains(category) {
            continue;
        }
        let mut rows: Vec<El<'_>> = Vec::new();
        for item in app.catalog.apps.iter().filter(|item| item.category == category) {
            let selected = app.selected_apps.contains(&item.id);
            let package = match app.manager {
                PackageManager::Winget => item.winget.as_deref(),
                PackageManager::Chocolatey => item.choco.as_deref(),
            };
            let mut trailing = Row::new().spacing(8).align_y(Alignment::Center);
            if let Some(installed) = app.installed.get(&item.id) {
                let latest = item.winget.as_ref().and_then(|id| app.upgrades.get(id));
                let version = match latest {
                    Some(latest) => format!("{installed} -> {latest}"),
                    None => installed.clone(),
                };
                trailing = trailing.push(dot(if latest.is_some() { p.amber } else { p.green }));
                trailing = trailing.push(mono(version, p.ink_secondary));
            }
            if item.foss {
                trailing = trailing.push(badge(p, t(app.language, Msg::FossBadge), p.ink_tertiary));
            }
            trailing = trailing.push(icon_button(p, Icon::Eye, Message::Inspect(Inspected::App(item.id.clone()))));
            rows.push(list_row(
                p,
                Some(check(p, selected, Message::Apps(AppsMessage::Toggled(item.id.clone())))),
                item.name.as_str(),
                package.unwrap_or(t(app.language, Msg::NotAvailableFromSource)),
                trailing.into(),
                Some(Message::Apps(AppsMessage::Toggled(item.id.clone()))),
            ));
        }
        sections = sections.push(group_titled(p, category, rows));
    }
    scroll_area(p, sections)
}
