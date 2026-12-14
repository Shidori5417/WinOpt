pub(crate) struct Profile {
    pub(crate) key: &'static str,
    pub(crate) title: &'static str,
    pub(crate) description: &'static str,
    pub(crate) ids: &'static [&'static str],
}

pub(crate) const PRESETS: &[Profile] = &[
    Profile {
        key: "dengeli",
        title: "Dengeli",
        description: "Dengeli güç planı ve daha az öneri.",
        ids: &[
            "power.plan.balanced",
            "tips.off",
            "suggestions.settings.off",
        ],
    },
    Profile {
        key: "oyun",
        title: "Oyun",
        description: "Oyun Modu ve arka plan kaydı tercihleri.",
        ids: &[
            "gaming.mode.on",
            "gaming.backgroundrecording.off",
            "gaming.gamedvr.off",
        ],
    },
    Profile {
        key: "rekabetci",
        title: "Rekabetçi oyun",
        description: "Arka plan kaydını ve fare ivmesini kapatır. FPS artışı garanti edilmez.",
        ids: &[
            "gaming.mode.on",
            "gaming.backgroundrecording.off",
            "gaming.gamedvr.off",
            "mouse.acceleration.off",
            "perf.minimize.off",
        ],
    },
    Profile {
        key: "dusuk",
        title: "Düşük donanım",
        description: "Animasyonları ve şeffaflığı azaltır.",
        ids: &[
            "perf.minimize.off",
            "perf.taskbar.off",
            "perf.drag.outline",
            "appearance.transparency.off",
            "widgets.off",
        ],
    },
    Profile {
        key: "dizustu",
        title: "Dizüstü",
        description: "Etkin güç planında pilde ekran ve uyku sürelerini kısaltır.",
        ids: &[
            "power.display.dc.5",
            "power.sleep.dc.10",
            "appearance.transparency.off",
        ],
    },
    Profile {
        key: "gizlilik",
        title: "Gizlilik",
        description: "Çevrimiçi konuşma, yazma verileri ve kişiselleştirilmiş önerileri sınırlar.",
        ids: &[
            "speech.online.off",
            "typing.data.off",
            "tailored.off",
            "feedback.never",
            "recall.user.off",
        ],
    },
    Profile {
        key: "gelistirici",
        title: "Geliştirici",
        description: "Dosya uzantılarını, gizli öğeleri ve uzun yolları etkinleştirir.",
        ids: &[
            "explorer.extensions.show",
            "explorer.hidden.show",
            "system.longpaths",
            "taskbar.endtask",
        ],
    },
    Profile {
        key: "minimal",
        title: "Minimal Windows",
        description: "Araç takımları, ipuçları ve tanıtımları gizler. Uygulama kaldırmaz.",
        ids: &[
            "widgets.off",
            "tips.off",
            "welcome.off",
            "start.promos.off",
            "explorer.syncads.off",
            "suggestions.settings.off",
        ],
    },
];
