//! Plugin channels and book data.

use crate::item_icons::to_slot_item;
use crate::session::GameSession;
use valkyria_protocol::decode_s3f_trade_list;
use valkyria_ui::book_and_tooltips::BookScreenState;
use valkyria_ui::extra_containers_ui::MerchantRecipeUi;

impl GameSession {
    pub(super) fn handle_custom_payload_packet(&mut self, channel: String, data: Vec<u8>) {
        if channel == "MC|TrList" {
            if let Some((wid, offers)) = decode_s3f_trade_list(&data)
                && self.open_container().is_some_and(|c| c.window_id as i32 == wid)
            {
                self.merchant_state.recipes = offers
                    .into_iter()
                    .map(|o| MerchantRecipeUi {
                        buy_first: to_slot_item(
                            &o.buy_a,
                            &self.block_atlas,
                            &self.item_atlas,
                            Some(&self.block_icon_atlas),
                        ),
                        buy_second: o.buy_b.as_ref().map(|b| {
                            to_slot_item(b, &self.block_atlas, &self.item_atlas, Some(&self.block_icon_atlas))
                        }),
                        sell: to_slot_item(
                            &o.sell,
                            &self.block_atlas,
                            &self.item_atlas,
                            Some(&self.block_icon_atlas),
                        ),
                        uses: o.uses.max(0) as u32,
                        max_uses: o.max_uses.max(0) as u32,
                        is_disabled: o.disabled,
                    })
                    .collect();
                let max_idx = self.merchant_state.recipes.len().saturating_sub(1);
                self.merchant_state.selected_recipe = self.merchant_state.selected_recipe.min(max_idx);
            }
        } else if channel == "MC|Brand" {
            // Exact vanilla `NetHandlerPlayClient.handleCustomPayload("MC|Brand")`
            // (`NetHandlerPlayClient.java:1445-1446`): VarInt-prefixed UTF-8 string (`PacketBuffer.readStringFromBuffer`).
            if !data.is_empty() {
                let mut idx = 0usize;
                let mut str_len = 0i32;
                let mut shift = 0u32;
                let mut parsed_varint = false;
                while idx < data.len() && shift < 35 {
                    let b = data[idx];
                    idx += 1;
                    str_len |= ((b & 0x7F) as i32) << shift;
                    if (b & 0x80) == 0 {
                        parsed_varint = true;
                        break;
                    }
                    shift += 7;
                }
                let brand_str = if parsed_varint && str_len >= 0 && idx.saturating_add(str_len as usize) <= data.len() {
                    String::from_utf8_lossy(&data[idx..idx + str_len as usize]).into_owned()
                } else {
                    String::from_utf8_lossy(&data).into_owned()
                };
                if !brand_str.is_empty() {
                    self.server_brand = Some(brand_str);
                }
            }
        } else if channel == "MC|BOpen"
            && let Some(st) = self.inventory.held_item()
            && st.item_id == 387
        {
            // Exact vanilla `NetHandlerPlayClient.java:1447-1452`: `MC|BOpen` ONLY opens
            // `Items.written_book` (`387`), NOT unsigned `writable_book` (`386`).
            let mut pages = Vec::new();
            let mut title = String::new();
            let mut author = String::new();
            if let Some(root) = &st.nbt {
                if let Some(t) = root.get_string("title") {
                    title = t.to_owned();
                }
                if let Some(a) = root.get_string("author") {
                    author = a.to_owned();
                }
                if let Some(valkyria_nbt::NbtTag::List(list)) = root.get("pages") {
                    for tag in list {
                        if let valkyria_nbt::NbtTag::String(raw) = tag {
                            pages.push(raw.clone());
                        }
                    }
                }
            }
            self.book_screen = Some(BookScreenState::open_written_json(title, author, &pages));
        }
    }
}
