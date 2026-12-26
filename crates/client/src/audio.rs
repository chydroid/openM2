//! C-T10：音效事件层（F13.16，ADR 0006）。
//!
//! 客户端不做裁决：音效由服务端事件驱动，映射确定性（同事件同 cue）。
//! 发声层可插拔（AudioBackend）：headless 用 NullBackend 记录调用；
//! 实机 RodioBackend 随音频素材 v1 落地（ADR 0006，三平台发声待远程 CI）。

/// 音效事件（服务端推送；与战斗/物品事件一一对应）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundEvent {
    Attack,
    Hit,
    Miss,
    Spell,
    Pickup,
    LevelUp,
}

/// 一条音效提示（素材名 + 音量百分比）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundCue {
    /// 素材名（sample 音频包内路径，不含扩展名）。
    pub name: &'static str,
    /// 音量（0..=100；主音量与事件音量叠加后钳制）。
    pub volume: u8,
}

/// 事件 → cue 映射（确定性；素材为自制 CC0 WAV，ADR 0006）。
pub fn cue_for(ev: SoundEvent) -> SoundCue {
    let (name, volume) = match ev {
        SoundEvent::Attack => ("sfx/attack", 80),
        SoundEvent::Hit => ("sfx/hit", 90),
        SoundEvent::Miss => ("sfx/miss", 60),
        SoundEvent::Spell => ("sfx/spell", 85),
        SoundEvent::Pickup => ("sfx/pickup", 70),
        SoundEvent::LevelUp => ("sfx/levelup", 100),
    };
    SoundCue { name, volume }
}

/// 发声后端（可插拔；实机 RodioBackend 后续实现，ADR 0006）。
pub trait AudioBackend {
    fn play(&mut self, cue: &SoundCue);
}

/// headless 后端：记录调用（测试断言用）。
#[derive(Clone, Debug, Default)]
pub struct NullBackend {
    pub played: Vec<SoundCue>,
}

impl AudioBackend for NullBackend {
    fn play(&mut self, cue: &SoundCue) {
        self.played.push(cue.clone());
    }
}

/// 音效状态（主音量/静音开关 + 后端）。
#[derive(Clone, Debug)]
pub struct AudioState<B: AudioBackend> {
    pub enabled: bool,
    /// 主音量（0..=100）。
    pub master_volume: u8,
    pub backend: B,
}

impl Default for AudioState<NullBackend> {
    fn default() -> Self {
        Self {
            enabled: true,
            master_volume: 100,
            backend: NullBackend::default(),
        }
    }
}

impl<B: AudioBackend> AudioState<B> {
    /// 服务端事件 → 发声（静音/零音量不发声；音量叠加钳制）。
    pub fn on_event(&mut self, ev: SoundEvent) {
        if !self.enabled || self.master_volume == 0 {
            return;
        }
        let mut cue = cue_for(ev);
        cue.volume = ((cue.volume as u16 * self.master_volume as u16) / 100) as u8;
        self.backend.play(&cue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.16 验收：事件映射确定性（同事件同 cue，六事件全覆盖）。
    #[test]
    fn cue_mapping_deterministic() {
        let evs = [
            SoundEvent::Attack,
            SoundEvent::Hit,
            SoundEvent::Miss,
            SoundEvent::Spell,
            SoundEvent::Pickup,
            SoundEvent::LevelUp,
        ];
        for ev in evs {
            assert_eq!(cue_for(ev), cue_for(ev));
            assert!(cue_for(ev).name.starts_with("sfx/"));
            assert!(cue_for(ev).volume <= 100);
        }
        // 不同事件不同素材
        assert_ne!(
            cue_for(SoundEvent::Hit).name,
            cue_for(SoundEvent::Miss).name
        );
    }

    /// F13.16 验收：NullBackend 记录调用；静音/零音量不发声；主音量叠加。
    #[test]
    fn null_backend_records_and_mute_works() {
        let mut a = AudioState::default();
        a.on_event(SoundEvent::Attack);
        a.on_event(SoundEvent::LevelUp);
        assert_eq!(a.backend.played.len(), 2);
        assert_eq!(a.backend.played[0].name, "sfx/attack");
        assert_eq!(a.backend.played[1].volume, 100);
        // 主音量 50：事件音量减半
        a.master_volume = 50;
        a.on_event(SoundEvent::Hit); // 90 * 50 / 100 = 45
        assert_eq!(a.backend.played[2].volume, 45);
        // 静音与零音量不发声
        a.enabled = false;
        a.on_event(SoundEvent::Spell);
        a.enabled = true;
        a.master_volume = 0;
        a.on_event(SoundEvent::Spell);
        assert_eq!(a.backend.played.len(), 3);
    }
}
