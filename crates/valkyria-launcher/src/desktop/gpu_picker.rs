//! Query Vulkan in the client process so listing devices cannot freeze the launcher.
use super::*;
use valkyria_core::gpu::{Adapter, LIST_ARG};

#[derive(Default)]
pub(super) enum Picker {
    #[default]
    Idle,
    Loading(thread::JoinHandle<Outcome<Vec<Adapter>>>),
    Ready(Vec<Adapter>),
    Failed(String),
}

fn discover(exe: PathBuf) -> Outcome<Vec<Adapter>> {
    let mut cmd = Command::new(exe);
    cmd.arg(LIST_ARG).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("The client could not enumerate Vulkan devices.".into());
    }
    let adapters: Vec<Adapter> = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Update the launcher and game together.".to_string())?;
    if adapters.is_empty() {
        return Err("No Vulkan GPU detected. Check your graphics driver.".into());
    }
    Ok(adapters)
}

impl Picker {
    pub fn update(&mut self, root: &Path, ui: &Ui) {
        if matches!(self, Self::Idle) {
            let Some((exe, _)) = find_client_binary(root) else {
                *self = Self::Failed("Client missing. Run VALK Setup again.".into());
                return;
            };
            *self = Self::Loading(thread::spawn(move || discover(exe)));
        }
        if let Self::Loading(job) = self {
            if !job.is_finished() {
                ui.ctx().request_repaint_after(Duration::from_millis(80));
                return;
            }
            if let Self::Loading(job) = std::mem::take(self) {
                *self = match job.join() {
                    Ok(Ok(cards)) => Self::Ready(cards),
                    Ok(Err(message)) => Self::Failed(message),
                    Err(_) => Self::Failed("Could not check the installed GPUs.".into()),
                };
            }
        }
    }

    fn cards(&self) -> &[Adapter] {
        match self {
            Self::Ready(cards) => cards,
            _ => &[],
        }
    }

    fn selected(&self, id: &str) -> Option<&Adapter> {
        self.cards().iter().find(|gpu| gpu.id == id)
    }

    pub fn description(&self, id: &str) -> &'static str {
        match self {
            Self::Idle | Self::Loading(_) => "Checking Vulkan…",
            Self::Failed(_) => "GPU scan failed",
            Self::Ready(_) => match self.selected(id) {
                Some(gpu) if gpu.integrated => "Integrated GPU",
                Some(_) => "Next game launch",
                None if id.is_empty() => "Next game launch",
                None => "GPU unavailable",
            },
        }
    }

    pub fn controls(&mut self, ui: &mut Ui, id: &mut String) {
        if matches!(self, Self::Loading(_)) {
            ui.spinner();
            return;
        }
        if let Self::Failed(error) = self {
            if ui.button("Retry").on_hover_text(error.as_str()).clicked() {
                *self = Self::Idle;
            }
        }
        let label = self.selected(id).map(|card| card.name.as_str())
            .unwrap_or(if id.is_empty() { "Auto" } else { "Unavailable" }).to_owned();
        let width = (ui.available_width() - 12.).clamp(124., 324.);
        ui.spacing_mut().interact_size.y = 36.;
        ui.spacing_mut().button_padding = vec2(12., 7.);
        ComboBox::from_id_salt("vulkan-device")
            .selected_text(RichText::new(&label).font(semibold(13.)))
            .width(width)
            .truncate()
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = 31.;
                ui.spacing_mut().button_padding = vec2(8., 6.);
                ui.spacing_mut().item_spacing.y = 3.;
                ui.selectable_value(id, String::new(), "Auto");
                for (i, card) in self.cards().iter().enumerate() {
                    let mut name = card.name.clone();
                    if self.cards().iter().filter(|a| a.name == card.name).count() > 1 {
                        name.push_str(&format!(" #{}", i + 1));
                    }
                    if card.integrated {
                        name.push_str(" · Integrated");
                    }
                    ui.selectable_value(id, card.id.clone(), name);
                }
            }).response.on_hover_text(format!("{label} · Applies on next launch"));
    }
}

pub(super) fn renderer(ui: &mut Ui, current: &mut GameRenderer) {
    ui.spacing_mut().interact_size.y = 36.;
    ui.spacing_mut().button_padding = vec2(12., 7.);
    ComboBox::from_id_salt("game-renderer")
        .selected_text(RichText::new(current.label()).font(semibold(13.)))
        .width((ui.available_width() - 12.).clamp(170., 252.))
        .show_ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 31.;
            ui.spacing_mut().item_spacing.y = 3.;
            for &mode in GameRenderer::CHOICES {
                ui.selectable_value(current, mode, mode.label()).on_hover_text(mode.description());
            }
        }).response.on_hover_text("Applies on the next game launch");
}
