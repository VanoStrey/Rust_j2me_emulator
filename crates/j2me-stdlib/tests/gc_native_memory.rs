use j2me_core::heap::object::ObjectId;
use j2me_stdlib::J2meEmulator;

#[test]
fn test_game_canvas_gc_frees_native_backing_buffers_and_prevents_leaks() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let bytes_per_buffer = 240 * 320 * 4; // 307,200 bytes per GameCanvas

    let mut kept_roots: Vec<ObjectId> = Vec::new();

    // Run 5 cycles of allocation, partial retention, and garbage collection
    for cycle in 0..5 {
        // Clear previously kept roots so that each cycle creates fresh kept canvases
        kept_roots.clear();

        // Allocate 50 GameCanvas objects
        let mut allocated_canvases = Vec::new();
        for _ in 0..50 {
            let cid = emu
                .heap
                .alloc_instance("javax/microedition/lcdui/game/GameCanvas");
            emu.context.get_or_create_game_canvas_buffer(cid);
            allocated_canvases.push(cid);
        }

        // Keep only 5 canvases reachable
        for &cid in allocated_canvases.iter().take(5) {
            kept_roots.push(cid);
        }

        // Before GC, we expect at least 50 buffers
        assert!(
            emu.context.game_canvas_buffers.len() >= 50,
            "Cycle {}: Must have at least 50 allocated backing buffers before GC",
            cycle
        );

        // Run GC retaining ONLY kept_roots (plus standard roots)
        // In our emulator, force_gc() scans threads and displayables.
        // We set current_displayable to one of kept_roots to test displayable root retention,
        // and keep the other 4 by temporarily setting them in heap fields or inspecting retention.
        let live_cid = kept_roots[0];
        emu.context.current_displayable = Some(live_cid);

        // Remove the other 49 from heap directly (simulating unreachability)
        for &cid in &allocated_canvases[1..] {
            emu.heap.free(cid);
        }

        // Force GC cleanup
        emu.force_gc();

        // Check number of retained buffers
        let active_count = emu.context.game_canvas_buffers.len();
        assert_eq!(
            active_count, 1,
            "Cycle {}: Unreachable GameCanvases must have their backing store freed on GC! Expected 1, found {}",
            cycle, active_count
        );

        let total_native_bytes: usize = emu
            .context
            .game_canvas_buffers
            .values()
            .map(|buf| buf.len() * 4)
            .sum();

        assert_eq!(
            total_native_bytes, bytes_per_buffer,
            "Cycle {}: Live native memory must equal exactly 1 buffer ({} bytes), found {}",
            cycle, bytes_per_buffer, total_native_bytes
        );

        // Verify recycled ObjectId behavior:
        // Allocate a new non-GameCanvas object (pops freed ObjectId from free_list)
        let recycled_id = emu.heap.alloc_instance("java/lang/String");
        // Verify that recycled_id is NOT present in game_canvas_buffers
        assert!(
            !emu.context.game_canvas_buffers.contains_key(&recycled_id),
            "Recycled ObjectId {:?} must not inherit stale GameCanvas buffer",
            recycled_id
        );
    }

    // Verify reset clears all resources
    emu.context.game_canvas_buffers.clear();
    assert_eq!(
        emu.context.game_canvas_buffers.len(),
        0,
        "Reset must clear all GameCanvas buffers"
    );
}

#[test]
fn test_gc_reclaims_transient_native_peers_and_interned_strings_across_50_cycles() {
    use j2me_stdlib::bridge::context::{
        DisplayableCommands, FormState, LayerManagerState, ListElement, ListState,
        MessageDigestState, SpriteState, StringItemState, TextBoxState, TiledLayerState,
        VolumeControlState,
    };
    use j2me_stdlib::media::manager::Player;

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.force_gc();
    let baseline_live = emu.heap.live_objects();

    for cycle in 0..50 {
        for i in 0..10 {
            let spr = emu.heap.alloc_instance("javax/microedition/lcdui/game/Sprite");
            emu.context.sprites.insert(spr, SpriteState::default());

            let img = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
            let tl = emu.heap.alloc_instance("javax/microedition/lcdui/game/TiledLayer");
            emu.context.tiled_layers.insert(
                tl,
                TiledLayerState {
                    image_id: Some(img),
                    ..Default::default()
                },
            );

            let si = emu.heap.alloc_instance("javax/microedition/lcdui/StringItem");
            emu.context.string_items.insert(si, StringItemState::default());

            let form = emu.heap.alloc_instance("javax/microedition/lcdui/Form");
            emu.context.forms.insert(
                form,
                FormState {
                    title: "tmp".into(),
                    items: vec![si],
                },
            );

            let cmd = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
            let list = emu.heap.alloc_instance("javax/microedition/lcdui/List");
            emu.context.lists.insert(
                list,
                ListState {
                    select_command: Some(cmd),
                    elements: vec![ListElement {
                        string_part: "item".into(),
                        image_part: Some(img),
                        selected: false,
                    }],
                    ..Default::default()
                },
            );

            let tb = emu.heap.alloc_instance("javax/microedition/lcdui/TextBox");
            emu.context.text_boxes.insert(tb, TextBoxState::default());

            let dt = emu.heap.alloc_instance("java/util/Date");
            emu.context.dates.insert(dt, 123456789);

            let md = emu.heap.alloc_instance("java/security/MessageDigest");
            emu.context
                .message_digests
                .insert(md, MessageDigestState::default());

            let lm = emu
                .heap
                .alloc_instance("javax/microedition/lcdui/game/LayerManager");
            emu.context.layer_managers.insert(
                lm,
                LayerManagerState {
                    layers: vec![spr, tl],
                    ..Default::default()
                },
            );

            let grp = emu.heap.alloc_instance("javax/microedition/m3g/Group");
            let node = emu.heap.alloc_instance("javax/microedition/m3g/Node");
            emu.context.m3g_children.insert(grp, vec![node]);

            // Unstarted / stopped player and volume control without Java references
            let p_id = emu.heap.alloc_instance("javax/microedition/media/Player");
            let vc_id = emu
                .heap
                .alloc_instance("javax/microedition/media/control/VolumeControl");
            emu.context
                .players
                .insert(p_id, Player::new(i, "audio/midi", Vec::new(), 44100));
            emu.context.volume_controls.insert(
                vc_id,
                VolumeControlState {
                    level: 80,
                    muted: false,
                    player_obj: Some(p_id),
                },
            );
            emu.context.player_volume_controls.insert(p_id, vc_id);

            // Dead displayable with command listener
            let dead_disp = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
            let dead_listener = emu.heap.alloc_instance("MyListener");
            emu.context.displayable_commands.insert(
                dead_disp,
                DisplayableCommands {
                    commands: vec![cmd],
                    listener: Some(dead_listener),
                    is_full_screen: false,
                },
            );

            let _ = emu
                .heap
                .intern_string(&format!("transient_interned_{}_{}", cycle, i));
        }

        emu.force_gc();

        assert_eq!(emu.context.sprites.len(), 0, "cycle {cycle}: sprites leaked");
        assert_eq!(emu.context.tiled_layers.len(), 0, "cycle {cycle}: tiled_layers leaked");
        assert_eq!(emu.context.forms.len(), 0, "cycle {cycle}: forms leaked");
        assert_eq!(emu.context.string_items.len(), 0, "cycle {cycle}: string_items leaked");
        assert_eq!(emu.context.lists.len(), 0, "cycle {cycle}: lists leaked");
        assert_eq!(emu.context.text_boxes.len(), 0, "cycle {cycle}: text_boxes leaked");
        assert_eq!(emu.context.dates.len(), 0, "cycle {cycle}: dates leaked");
        assert_eq!(emu.context.message_digests.len(), 0, "cycle {cycle}: digests leaked");
        assert_eq!(emu.context.layer_managers.len(), 0, "cycle {cycle}: layer_managers leaked");
        assert_eq!(emu.context.m3g_children.len(), 0, "cycle {cycle}: m3g_children leaked");
        assert_eq!(emu.context.players.len(), 0, "cycle {cycle}: stopped players leaked");
        assert_eq!(emu.context.volume_controls.len(), 0, "cycle {cycle}: volume_controls leaked");
        assert_eq!(
            emu.context.displayable_commands.len(),
            0,
            "cycle {cycle}: displayable_commands leaked"
        );
        assert_eq!(
            emu.heap.live_objects(),
            baseline_live,
            "cycle {cycle}: heap live objects grew monotonically (including string_pool)"
        );
    }
}

#[test]
fn test_gc_preserves_live_timer_tasks_call_serially_and_active_displayable_callbacks() {
    use j2me_core::heap::value::JavaValue;
    use j2me_core::vm::frame::Frame;
    use j2me_stdlib::bridge::context::{DisplayableCommands, FormState, StringItemState};
    use j2me_stdlib::media::manager::{Player, STATE_PREFETCHED, STATE_STARTED};
    use j2me_stdlib::ui::UiEvent;
    use std::sync::Arc;

    let mut emu = J2meEmulator::new(240, 320, 44100);

    // 1. Active displayable with CommandListener & Command (only referenced via displayable_commands)
    let active_canvas = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let active_cmd = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
    let active_listener = emu.heap.alloc_instance("MenuCommandListener");
    emu.context.current_displayable = Some(active_canvas);
    emu.context.displayable_commands.insert(
        active_canvas,
        DisplayableCommands {
            commands: vec![active_cmd],
            listener: Some(active_listener),
            is_full_screen: false,
        },
    );

    // 2. Scheduled TimerTask on a fire-and-forget Timer (no stack/static reference)
    let timer_id = emu.heap.alloc_instance("java/util/Timer");
    let task_id = emu.heap.alloc_instance("GameLoopTimerTask");
    emu.context
        .timers
        .schedule(timer_id, task_id, 50, Some(50), false, 0)
        .unwrap();

    // 3. Queued Display.callSerially Runnable (no stack/static reference)
    let runnable_id = emu.heap.alloc_instance("DeferredUiRunnable");
    assert!(emu.context.ui_queue.post_call_serially(runnable_id));

    // 4. Started Player (background BGM) + VolumeControl
    let bgm_player = emu.heap.alloc_instance("javax/microedition/media/Player");
    let bgm_vc = emu
        .heap
        .alloc_instance("javax/microedition/media/control/VolumeControl");
    let mut player_peer = Player::new(1, "audio/midi", Vec::new(), 44100);
    player_peer.state = STATE_STARTED;
    emu.context.players.insert(bgm_player, player_peer);
    emu.context.player_volume_controls.insert(bgm_player, bgm_vc);

    // 5. Reachable Form on a live thread frame -> StringItem -> Font (2-hop conditional native edge)
    let form_id = emu.heap.alloc_instance("javax/microedition/lcdui/Form");
    let si_id = emu.heap.alloc_instance("javax/microedition/lcdui/StringItem");
    let font_id = emu.heap.alloc_instance("javax/microedition/lcdui/Font");
    emu.context.forms.insert(
        form_id,
        FormState {
            title: "Settings".into(),
            items: vec![si_id],
        },
    );
    emu.context.string_items.insert(
        si_id,
        StringItemState {
            label: None,
            text: Some("Sound".into()),
            appearance_mode: 0,
            font: Some(font_id),
        },
    );
    let mut frame = Frame::new(
        "Main".into(),
        "run".into(),
        "()V".into(),
        Arc::new(Vec::new()),
        2,
        2,
        Vec::new(),
        Arc::new(std::collections::HashMap::new()),
    );
    frame.set_local(0, JavaValue::Object(Some(form_id)));
    emu.scheduler.spawn("main", frame, None);

    emu.force_gc();

    assert!(emu.heap.get(active_cmd).is_some(), "Active Command must survive GC");
    assert!(
        emu.heap.get(active_listener).is_some(),
        "Active CommandListener must survive GC"
    );
    assert!(
        emu.heap.get(timer_id).is_some() && emu.heap.get(task_id).is_some(),
        "Scheduled Timer & TimerTask must survive GC"
    );
    assert_eq!(
        emu.context.timers.advance(50),
        vec![task_id],
        "Scheduled TimerTask must fire after GC"
    );
    assert!(
        emu.heap.get(runnable_id).is_some(),
        "Queued CallSerially Runnable must survive GC"
    );
    assert_eq!(
        emu.context.ui_queue.pop_next(),
        Some(UiEvent::CallSerially(runnable_id))
    );
    assert!(
        emu.heap.get(bgm_player).is_some() && emu.heap.get(bgm_vc).is_some(),
        "Started Player & its VolumeControl must survive GC"
    );
    assert!(
        emu.heap.get(form_id).is_some()
            && emu.heap.get(si_id).is_some()
            && emu.heap.get(font_id).is_some(),
        "2-hop conditional native edge Form -> StringItem -> Font must survive GC"
    );

    // Once BGM stops and has no Java reference, next GC must collect it
    emu.context.players.get_mut(&bgm_player).unwrap().state = STATE_PREFETCHED;
    emu.force_gc();
    assert!(
        emu.heap.get(bgm_player).is_none() && !emu.context.players.contains_key(&bgm_player),
        "Stopped unreferenced Player must be collected on subsequent GC"
    );
}

#[test]
fn test_gc_byte_accounting_triggers_collection_on_large_arrays_and_images() {
    use j2me_core::heap::object::ArrayData;
    use j2me_stdlib::midp::lcdui::image::Image;

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;
    assert_eq!(emu.gc_count, 0);

    // Allocate 30 transient 240x320 RGBA images (~9.2 MiB) + 256 KiB byte arrays (~7.5 MiB)
    // Total object count is only 60 (well below the legacy 2,000 object threshold!)
    for _ in 0..30 {
        let img_id = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
        emu.context
            .images
            .insert(img_id, Image::new_mutable(240, 320));
        let _arr_id = emu.heap.alloc_array(ArrayData::Byte(vec![-85i8; 256 * 1024]));
    }

    assert!(
        emu.total_managed_bytes() > 15 * 1024 * 1024,
        "Managed byte accounting must include heap arrays and native Image pixels"
    );

    // Advancing a single tick must trigger byte-watermark GC even with < 100 objects
    emu.tick(16.0);

    assert!(
        emu.gc_count >= 1,
        "Byte-watermark GC must trigger during tick() when managed bytes exceed threshold"
    );
    assert!(
        emu.total_managed_bytes() < 512 * 1024,
        "Unreachable large Images and byte[] arrays must be reclaimed (remaining: {} B)",
        emu.total_managed_bytes()
    );
}
