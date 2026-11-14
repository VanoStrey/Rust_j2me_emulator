use j2me_core::heap::object::ObjectId;
use j2me_core::threads::green_thread::{GreenThread, ThreadId, ThreadState};
use j2me_core::vm::frame::Frame;
use j2me_core::vm::instruction::Instruction;
use j2me_stdlib::bridge::context::{TestVerdict, GuestExceptionRecord};
use j2me_stdlib::J2meEmulator;
use std::collections::HashMap;
use std::sync::Arc;

fn make_active_emu() -> J2meEmulator {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;
    emu.context.current_displayable = Some(ObjectId(1));
    emu.midlet_obj = Some(ObjectId(2));
    emu.context.framebuffer[0] = 0x00FF0000; // red pixel (non-black)
    emu.context.framebuffer_changes_count = 10;
    emu.context.fb_publishes_count = 10;

    let dummy_frame = Frame::new(
        "Game".to_string(),
        "run".to_string(),
        "()V".to_string(),
        Arc::new(vec![Instruction::Nop]),
        1,
        1,
        vec![],
        Arc::new(HashMap::new()),
    );
    let mut thread = GreenThread::new(ThreadId(1), "main".to_string(), dummy_frame, None);
    thread.instructions_executed = 1000;
    emu.scheduler.threads.push(thread);
    emu
}

#[test]
fn test_case_01_gameplay_without_checkpoints_yields_partial() {
    let mut emu = make_active_emu();
    emu.context.input_delivered_count = 5;
    emu.context.input_affected_game_state = true;

    // Checkpoints NOT met (expected_checkpoints_met = false)
    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, false);
    assert_eq!(rep.verdict, TestVerdict::Partial, "GAMEPLAY without checkpoints must be Partial");
    assert!(!rep.dimensions.gameplay_progress);
}

#[test]
fn test_case_02_gameplay_with_undelivered_input_yields_partial() {
    let emu = make_active_emu();
    // Zero input delivered
    assert_eq!(emu.context.input_delivered_count, 0);

    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "GAMEPLAY with zero input must be Partial");
    assert!(!rep.dimensions.input_delivery);
    assert!(!rep.dimensions.input_consumption);
}

#[test]
fn test_case_03_gameplay_delivered_but_unread_input_yields_partial() {
    let mut emu = make_active_emu();
    emu.context.input_delivered_count = 10;
    emu.context.input_affected_game_state = false; // Never consumed by game

    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "Unconsumed input in GAMEPLAY must be Partial");
    assert!(rep.dimensions.input_delivery);
    assert!(!rep.dimensions.input_consumption);
}

#[test]
fn test_case_04_gameplay_consumed_input_but_no_state_change_yields_partial() {
    let mut emu = make_active_emu();
    emu.context.input_delivered_count = 5;
    emu.context.input_affected_game_state = true;
    emu.context.framebuffer_changes_count = 0; // Frozen framebuffer

    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "Zero framebuffer changes cannot yield Pass");
    assert!(!rep.dimensions.render_success);
}

#[test]
fn test_case_05_gameplay_animation_only_without_input_consumption_yields_partial() {
    let mut emu = make_active_emu();
    emu.context.framebuffer_changes_count = 500; // lots of idle animation changes
    emu.context.input_delivered_count = 10;
    emu.context.input_affected_game_state = false; // but game is locked in idle loop, input unread

    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "Idle animation alone must NOT pass GAMEPLAY");
    assert!(!rep.dimensions.input_consumption);
    assert!(!rep.dimensions.gameplay_progress);
}

#[test]
fn test_case_06_init_with_valid_splash_yields_pass() {
    let emu = make_active_emu();
    let rep = emu.evaluate_observability_for_scenario("INIT", false, true);
    assert_eq!(rep.verdict, TestVerdict::Pass, "Valid splash screen in INIT must Pass");
    assert!(rep.dimensions.render_success);
    assert!(rep.dimensions.load_success);
    assert!(rep.dimensions.lifecycle_success);
}

#[test]
fn test_case_07_init_with_fully_black_screen_yields_partial() {
    let mut emu = make_active_emu();
    // Fill framebuffer with pure black (0x00000000)
    for px in emu.context.framebuffer.iter_mut() {
        *px = 0x00000000;
    }

    let rep = emu.evaluate_observability_for_scenario("INIT", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "Pure black framebuffer must NOT Pass INIT");
    assert!(!rep.dimensions.render_success);
}

#[test]
fn test_case_08_input_smoke_without_consumption_yields_partial() {
    let mut emu = make_active_emu();
    emu.context.input_delivered_count = 5;
    emu.context.input_affected_game_state = false; // Input never handled by menu

    let rep = emu.evaluate_observability_for_scenario("INPUT_SMOKE", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "INPUT_SMOKE without event consumption must be Partial");
    assert!(rep.dimensions.input_delivery);
    assert!(!rep.dimensions.input_consumption);
}

#[test]
fn test_case_09_longrunning_with_deadlocked_thread_yields_fail() {
    let mut emu = make_active_emu();
    // Set all threads to blocked state (deadlock)
    for t in emu.scheduler.threads.iter_mut() {
        t.state = ThreadState::Blocked { monitor: ObjectId(999), pending_recursion: 1 };
    }

    let rep = emu.evaluate_observability_for_scenario("LONGRUNNING", false, true);
    assert_eq!(rep.verdict, TestVerdict::Fail, "Deadlocked threads in LONGRUNNING must Fail");
    assert!(rep.criteria.deadlock_suspected);
    assert!(!rep.dimensions.stability_success);
}

#[test]
fn test_case_10_longrunning_with_empty_polling_terminated_thread_yields_partial() {
    let mut emu = make_active_emu();
    // Thread has terminated / exited
    emu.scheduler.threads[0].state = ThreadState::Terminated;

    let rep = emu.evaluate_observability_for_scenario("LONGRUNNING", false, true);
    assert_eq!(rep.verdict, TestVerdict::Partial, "Terminated thread in LONGRUNNING must not Pass");
    assert!(!rep.dimensions.stability_success);
}

#[test]
fn test_case_11_strict_mode_with_uncaught_exception_yields_fail() {
    let mut emu = make_active_emu();
    emu.context.strict_mode = true;
    emu.context.exception_telemetry.fatal_guest_exception = Some(GuestExceptionRecord {
        exception_class: "java/lang/NullPointerException".to_string(),
        message: Some("Null pointer dereference in game loop".to_string()),
        class_name: "GameEngine".to_string(),
        method_name: "update".to_string(),
        descriptor: "()V".to_string(),
        pc: 42,
        stack_trace: vec!["GameEngine.update()V:42".to_string()],
        thread_name: "main".to_string(),
        caught: false,
    });

    let rep = emu.evaluate_observability_for_scenario("GAMEPLAY", false, true);
    assert_eq!(rep.verdict, TestVerdict::Fail, "Fatal guest exception in Strict Mode must Fail");
    assert!(rep.criteria.guest_exception);
    assert!(!rep.dimensions.lifecycle_success);
}
