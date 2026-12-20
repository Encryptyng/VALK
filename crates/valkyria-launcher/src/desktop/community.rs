//! Public links open the system browser only after an explicit click.
use super::*;

pub(super) const DISCORD: &str = "https://discord.gg/valkyria";
pub(super) const WEBSITE: &str = "https://valkclient.com/";
const SHORT_URL: &str = "https://valk.ing/";

// White Discord symbol from https://discord.com/branding, rasterized at 2x.
pub(super) fn discord_icon(ctx: &Context) -> TextureHandle {
    let img = image::load_from_memory(include_bytes!("../../ui/discord.png"))
        .expect("embedded Discord symbol")
        .into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    ctx.load_texture(
        "discord-symbol",
        ColorImage::from_rgba_unmultiplied(size, &img),
        TextureOptions::LINEAR,
    )
}

pub(super) fn icon(
    p: &Painter,
    discord: &TextureHandle,
    url: &str,
    center: Pos2,
    size: f32,
    ink: Color32,
) {
    if url == DISCORD {
        let rect =
            Rect::from_center_size(center, vec2(size, size * discord.aspect_ratio().recip()));
        p.image(
            discord.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            ink,
        );
    } else {
        let r = size * 0.43;
        let s = Stroke::new((size * 0.08).max(1.25), ink);
        p.circle_stroke(center, r, s);
        p.add(Shape::ellipse_stroke(center, vec2(r * 0.43, r), s));
        p.hline(center.x - r..=center.x + r, center.y, s);
    }
}

impl Desktop {
    pub(super) fn community_links(&self, ui: &Ui, left: f32, cy: f32, scale: f32) {
        let pal = palette(ui);
        let p = ui.painter();
        let k = scale.clamp(0.94, 1.17);
        let mut x = left;
        for (url, label) in [(DISCORD, "Join Discord"), (SHORT_URL, "valk.ing")] {
            let face = semibold((13.5 * k).round());
            let text = p.layout_no_wrap(label.into(), face, Color32::WHITE);
            let width = text.size().x + 48. * k;
            let rect = box_at(x - 7., cy - 17. * k, width + 14., 34. * k);
            let link = hit(ui, rect, url).on_hover_text(url);
            let hover = transition(ui.ctx(), link.id, link.hovered() || link.has_focus(), 0.14);
            let accent = if pal.light {
                pal.accent
            } else {
                Color32::from_rgb(201, 188, 255)
            };
            let ink = blend(pal.ink.gamma_multiply(0.93), accent, hover);
            p.rect_filled(rect, 9., pal.accent.gamma_multiply(0.12 * hover));
            if link.has_focus() {
                p.rect_stroke(rect, 9., Stroke::new(1_f32, accent));
            }
            let y = cy - hover;
            icon(
                p,
                &self.discord_icon,
                url,
                pos2(x + 10. * k, y),
                19. * k,
                accent,
            );
            p.galley_with_override_text_color(
                pos2(x + 28. * k, y - text.size().y * 0.5),
                text,
                ink,
            );
            glyph(
                p,
                "External",
                pos2(x + width - 6. * k + hover, y - hover),
                14. * k,
                ink,
            );
            if link.clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(url));
            }
            if url == DISCORD {
                x += width + 17. * k;
                p.vline(
                    x,
                    cy - 7. * k..=cy + 7. * k,
                    Stroke::new(1_f32, pal.sub.gamma_multiply(0.46)),
                );
                x += 17. * k;
            }
        }
    }
}
