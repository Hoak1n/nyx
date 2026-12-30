//! Что телефонам разрешено на этом ПК (настройки окна). Проверяется здесь, на ПК, для каждой команды.
use crate::config::Config;

pub const KEYS: [&str; 6] = ["allow_screen", "allow_files", "allow_clip", "allow_power", "allow_apps", "allow_media"];
pub const DENIED: &str = "Это выключено в настройках Nyx на ПК";

fn need(path: &str) -> Option<&'static str> {
    Some(match path {
        "power/cancel" | "files/cancel" => return None, // отменить начатое можно всегда
        "input" => KEYS[0],
        "apps/kill" | "games/launch" | "launcher/open" => KEYS[4],
        p => match p.split('/').next() {
            Some("screen") => KEYS[0],
            Some("files") => KEYS[1],
            Some("clip") => KEYS[2],
            Some("power") => KEYS[3],
            Some("media") => KEYS[5],
            Some("unlock") => crate::unlock::ALLOW,
            _ => return None,
        },
    })
}

pub fn ok(cfg: &Config, path: &str) -> bool {
    need(path).is_none_or(|k| cfg.get_bool(k, k != crate::unlock::ALLOW)) // разблокировку включают отдельно, сама она выключена
}

/// Для телефона: чего нельзя («screen», «files»…), чтобы не показывать мёртвые кнопки живыми.
pub fn denied(cfg: &Config) -> Vec<&'static str> {
    KEYS.iter().filter(|k| !cfg.get_bool(k, true)).map(|k| &k[6..])
        .chain((!cfg.get_bool(crate::unlock::ALLOW, false)).then_some("unlock")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Новая команда в закрываемом разделе не должна остаться без проверки.
    #[test]
    fn every_command_is_covered() {
        let open = ["status", "history", "power/cancel", "files/cancel", "apps/list", "disks", "games/list", "games/done", "games/cover", "launcher/list",
                    "launcher/icon", "plugins/list", "plugins/status", "plugins/action", "plugins/thumb", "remote/hello", "device/leave"];
        for p in crate::handlers().keys().copied().chain(["files/put", "screen/ws"]) {
            assert_eq!(need(p).is_none(), open.contains(&p), "{p}");
        }
    }
}
