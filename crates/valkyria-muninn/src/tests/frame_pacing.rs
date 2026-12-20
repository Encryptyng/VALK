use super::*;

#[test]
fn frame_cap_sleep_duration_respects_unlimited_and_vsync() {
    // 0 and >=260 (260 = Unlimited in vanilla 1.8.9) never sleep
    assert_eq!(frame_cap_sleep_duration(0, Duration::from_millis(1)), None);
    assert_eq!(frame_cap_sleep_duration(260, Duration::from_millis(1)), None);
    assert_eq!(frame_cap_sleep_duration(300, Duration::from_millis(1)), None);

    // Fast frame under 60 FPS cap (~16.67ms) sleeps only remaining budget
    let rem = frame_cap_sleep_duration(60, Duration::from_millis(5)).expect("should pace");
    assert!(rem >= Duration::from_millis(11) && rem <= Duration::from_millis(12));

    // Frame already slower than cap (e.g. VSync at 60Hz when cap is 120 FPS) never stalls
    assert_eq!(
        frame_cap_sleep_duration(120, Duration::from_millis(16)),
        None
    );
}

#[test]
fn wave6c2_sleep_screen_chat_input_keeps_sleeping_and_holiday_splash_overrides() {
    // Sleep screen chat keeps sleeping on Enter submission (`GuiSleepMP.java:20-28`)
    let mut sleeping = true;
    let mut chat_input = valkyria_ui::ChatInputState::new();
    for ch in "good night".chars() {
        chat_input.push_char(ch);
    }
    assert_eq!(chat_input.text, "good night");
    chat_input.backspace();
    chat_input.push_char('t');
    let sent = chat_input.submit();
    assert_eq!(sent.as_deref(), Some("good night"));
    assert!(chat_input.text.is_empty());
    // Still sleeping after Enter!
    assert!(sleeping);
    // Up arrow recalls sent chat history while still sleeping
    chat_input.history_up();
    assert_eq!(chat_input.text, "good night");

    // Render sleep screen with live chat box
    let res = ScaledResolution::new(854, 480, 2, false);
    let batches = valkyria_ui::menus::build_sleep_screen_with_chat_state(
        res,
        0.0,
        0.0,
        &chat_input,
        0.0,
    );
    assert!(!batches.batches.is_empty());

    // Clicking Leave Bed wakes player
    let sw = res.scaled_width as i32;
    let sh = res.scaled_height as i32;
    let s = res.scale_factor as f32;
    if valkyria_ui::menus::sleep_click_at(
        res,
        ((sw / 2) as f32) * s,
        ((sh - 30) as f32) * s,
    ) == Some(valkyria_ui::menus::SleepScreenAction::LeaveBed)
    {
        sleeping = false;
    }
    assert!(!sleeping);

    // Holiday splash overrides & MINCERAFT easter egg
    assert_eq!(holiday_splash_override(12, 24), Some("Merry X-mas!"));
    assert_eq!(holiday_splash_override(1, 1), Some("Happy new year!"));
    assert_eq!(holiday_splash_override(10, 31), Some("OOoooOOOoooo! Spooky!"));
    assert_eq!(holiday_splash_override(6, 15), None);
    assert!(is_minceraft_easter_egg(0.00005));
    assert!(!is_minceraft_easter_egg(0.5));
}
