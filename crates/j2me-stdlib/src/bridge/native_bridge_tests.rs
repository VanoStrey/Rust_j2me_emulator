use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::{ArrayCopyError, NativeBridge};
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;

#[cfg(test)]
mod vm_tests {
    use super::*;
    use crate::midp::lcdui::image::make_rgba;
    use j2me_core::threads::green_thread::ThreadState;
    use j2me_core::vm::frame::Frame;
    use std::sync::Arc;

    #[test]
    fn arraycopy_null_src_or_dst() {
        let mut heap = Heap::new();
        let arr = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        // null src
        let err1 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(None),
                JavaValue::Int(0),
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err1, Err(ArrayCopyError::NullPointer));

        // null dst
        let err2 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Object(None),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err2, Err(ArrayCopyError::NullPointer));
    }

    #[test]
    fn arraycopy_bounds_and_negative_indices() {
        let mut heap = Heap::new();
        let src = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        let dst = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));

        // Negative src_pos
        let e1 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(-1),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e1, Err(ArrayCopyError::IndexOutOfBounds));

        // Negative dst_pos
        let e2 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(-1),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e2, Err(ArrayCopyError::IndexOutOfBounds));

        // Negative length
        let e3 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(-5),
            ],
            &mut heap,
        );
        assert_eq!(e3, Err(ArrayCopyError::IndexOutOfBounds));

        // Out of bounds (srcPos + len > src.length)
        let e4 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(6),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e4, Err(ArrayCopyError::IndexOutOfBounds));
    }

    #[test]
    fn arraycopy_type_mismatch() {
        let mut heap = Heap::new();
        let src_int = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        let dst_byte = heap.alloc(ObjectData::Array(ArrayData::Byte(vec![0; 10])));

        let err = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src_int)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst_byte)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err, Err(ArrayCopyError::ArrayStore));
    }

    #[test]
    fn arraycopy_overlapping_ranges() {
        let mut heap = Heap::new();
        let arr = heap.alloc(ObjectData::Array(ArrayData::Int(vec![10, 20, 30, 40, 50])));

        // Copy arr[0..3] to arr[1..4] -> should become [10, 10, 20, 30, 50]
        let res = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Object(Some(arr)),
                JavaValue::Int(1),
                JavaValue::Int(3),
            ],
            &mut heap,
        );
        assert_eq!(res, Ok(()));

        if let Some(ObjectData::Array(ArrayData::Int(ref s))) = heap.get(arr) {
            assert_eq!(s, &[10, 10, 20, 30, 50]);
        }
    }

    #[test]
    fn thread_sleep_semantics() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // Dummy thread
        let frame = Frame::new(
            "Test".to_string(),
            "main".to_string(),
            "()V".to_string(),
            Arc::new(vec![]),
            2,
            2,
            vec![],
            Arc::new(std::collections::HashMap::new()),
        );
        let th_id = scheduler.spawn("test_th", frame, None);
        let th_idx = scheduler
            .threads
            .iter()
            .position(|t| t.id == th_id)
            .unwrap();

        // 1. Negative ms throws IllegalArgumentException
        let res_neg = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(-50)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert!(res_neg.is_err());
        assert!(res_neg.unwrap_err().contains("IllegalArgumentException"));

        // 2. sleep(0) yields quantum without blocking
        let res_zero = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert_eq!(res_zero, Ok(None));
        assert_eq!(scheduler.threads[th_idx].state, ThreadState::Ready);

        // 3. Positive sleep enters Sleeping state with wake_time
        scheduler.current_time_ms = 1000;
        let res_pos = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(250)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert_eq!(res_pos, Ok(None));
        assert_eq!(
            scheduler.threads[th_idx].state,
            ThreadState::Sleeping { wake_time_ms: 1250 }
        );
    }

    #[test]
    fn scheduler_sleep_quantum_and_multiple_threads_same_wake_time() {
        let mut scheduler = Scheduler::new(1000);

        let dummy_frame = || {
            Frame::new(
                "Test".to_string(),
                "main".to_string(),
                "()V".to_string(),
                Arc::new(vec![]),
                1,
                1,
                vec![],
                Arc::new(std::collections::HashMap::new()),
            )
        };

        let t1 = scheduler.spawn("th1", dummy_frame(), None);
        let t2 = scheduler.spawn("th2", dummy_frame(), None);

        // Put both to sleep with wake_time 100
        scheduler.current_time_ms = 80;
        scheduler.threads[0].state = ThreadState::Sleeping { wake_time_ms: 100 };
        scheduler.threads[1].state = ThreadState::Sleeping { wake_time_ms: 100 };

        // At t=96 (16ms tick), neither wakes up
        scheduler.tick_time(16);
        assert_eq!(scheduler.current_time_ms, 96);
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { .. }
        ));
        assert!(matches!(
            scheduler.threads[1].state,
            ThreadState::Sleeping { .. }
        ));
        assert_eq!(scheduler.next_ready_thread_index(), None);

        // At t=112 (another 16ms tick), both wake up and become Ready
        scheduler.tick_time(16);
        assert_eq!(scheduler.current_time_ms, 112);
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
        assert_eq!(scheduler.threads[1].state, ThreadState::Ready);

        // Round-robin picks t1 then t2 without starvation
        let idx1 = scheduler.next_ready_thread_index().unwrap();
        assert_eq!(scheduler.threads[idx1].id, t1);
        scheduler.threads[idx1].state = ThreadState::Ready;
        let idx2 = scheduler.next_ready_thread_index().unwrap();
        assert_eq!(scheduler.threads[idx2].id, t2);
    }

    #[test]
    fn m3g_background_set_color_clear_enable_and_color_state() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(1000);
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let bg_id = heap.alloc_instance("javax/microedition/m3g/Background");

        // <init>()V -> void (returns Ok(None))
        let res_init = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "<init>",
            "()V",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_init.unwrap(), None);

        // Initial state is true
        let res_is_clear = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear.unwrap(), Some(JavaValue::Int(1)));

        // setColorClearEnable(false) -> void (returns Ok(None))
        let res_set_false = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_false.unwrap(), None);

        // Verified changed state to 0
        let res_is_clear2 = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear2.unwrap(), Some(JavaValue::Int(0)));

        // setColor(0x00FF00AA) -> void
        let res_set_col = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColor",
            "(I)V",
            Some(bg_id),
            &[JavaValue::Int(0x00FF00AA)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_col.unwrap(), None);

        let res_get_col = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "getColor",
            "()I",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_get_col.unwrap(), Some(JavaValue::Int(0x00FF00AA)));

        // setColorClearEnable(true)
        let res_set_true = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_true.unwrap(), None);

        let res_is_clear3 = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear3.unwrap(), Some(JavaValue::Int(1)));

        // Depth clear enable testing
        let res_set_depth_f = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setDepthClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_depth_f.unwrap(), None);

        let res_is_depth = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isDepthClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_depth.unwrap(), Some(JavaValue::Int(0)));

        // Call without receiver must fail gracefully (NPE)
        let res_null_recv = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            None,
            &[JavaValue::Int(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res_null_recv.is_err());
    }

    #[test]
    fn scheduler_sleep_boundary_0_1_16_17() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(1000);
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let dummy_frame = || {
            Frame::new(
                "Test".to_string(),
                "main".to_string(),
                "()V".to_string(),
                Arc::new(vec![]),
                1,
                1,
                vec![],
                Arc::new(std::collections::HashMap::new()),
            )
        };
        let _t1 = scheduler.spawn("th1", dummy_frame(), None);

        // 1. sleep(0): acts as yield, thread remains Ready immediately
        let res0 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res0, Ok(None));
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 2. sleep(1): wake_time_ms is 1001
        scheduler.current_time_ms = 1000;
        let res1 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res1, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1001 }
        );
        scheduler.tick_time(16); // t = 1016 >= 1001 -> wakes up on 1st tick
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 3. sleep(16): wake_time_ms is 1016 + 16 = 1032
        let res16 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(16)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res16, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1032 }
        );
        scheduler.tick_time(16); // t = 1032 >= 1032 -> wakes up exactly at quantum boundary
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 4. sleep(17): wake_time_ms is 1032 + 17 = 1049
        let res17 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(17)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res17, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1049 }
        );
        scheduler.tick_time(16); // t = 1048 < 1049 -> stays Sleeping!
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1049 }
        ));
        scheduler.tick_time(16); // t = 1064 >= 1049 -> wakes up on 2nd tick!
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
    }

    #[test]
    fn midp_command_and_softkey_contract() {
        let mut heap = Heap::new();
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let disp_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");

        // Command 1: OK (type 4, priority 1) -> SOFT1
        let cmd1 = heap.alloc_instance("javax/microedition/lcdui/Command");
        let ok_str = heap.alloc_string("OK");
        heap.set_field(cmd1, "label", JavaValue::Object(Some(ok_str)));
        heap.set_field(cmd1, "commandType", JavaValue::Int(4));
        heap.set_field(cmd1, "priority", JavaValue::Int(1));

        // Command 2: Exit (type 7, priority 1) -> SOFT2
        let cmd2 = heap.alloc_instance("javax/microedition/lcdui/Command");
        let exit_str = heap.alloc_string("Exit");
        heap.set_field(cmd2, "label", JavaValue::Object(Some(exit_str)));
        heap.set_field(cmd2, "commandType", JavaValue::Int(7));
        heap.set_field(cmd2, "priority", JavaValue::Int(1));

        // Listener
        let listener_id = heap.alloc_instance("TestListener");

        // 1. Add single command
        context.add_command(disp_id, cmd1, &heap);
        let (s1, s2) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1, Some(cmd1));
        assert_eq!(s2, None);

        // 2. Add second command
        context.add_command(disp_id, cmd2, &heap);
        let (s1_both, s2_both) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1_both, Some(cmd1)); // OK -> SOFT1
        assert_eq!(s2_both, Some(cmd2)); // Exit -> SOFT2

        // 3. Set listener
        context.set_command_listener(disp_id, Some(listener_id));
        assert_eq!(
            context
                .displayable_commands
                .get(&disp_id)
                .and_then(|e| e.listener),
            Some(listener_id)
        );

        // 4. Replace listener
        let listener2_id = heap.alloc_instance("TestListener2");
        context.set_command_listener(disp_id, Some(listener2_id));
        assert_eq!(
            context
                .displayable_commands
                .get(&disp_id)
                .and_then(|e| e.listener),
            Some(listener2_id)
        );

        // 5. Remove Command 1
        context.remove_command(disp_id, cmd1);
        let (s1_after_rem, s2_after_rem) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1_after_rem, None);
        assert_eq!(s2_after_rem, Some(cmd2)); // Exit remains on SOFT2

        // 6. Switch Displayable cleans up or has isolated commands
        let disp2_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");
        let (d2_s1, d2_s2) = context.get_soft_commands(disp2_id, &heap);
        assert_eq!(d2_s1, None);
        assert_eq!(d2_s2, None);
    }

    #[test]
    fn test_data_input_stream_read_utf_modified_utf8_and_exceptions() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // Helper to construct a DataInputStream wrapping a ByteArrayInputStream with given bytes
        let make_dis = |bytes: &[u8], heap: &mut Heap| -> ObjectId {
            let b_arr = heap.alloc_array(ArrayData::Byte(bytes.iter().map(|&b| b as i8).collect()));
            let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
            heap.set_field(bais, "buf", JavaValue::Object(Some(b_arr)));
            heap.set_field(bais, "pos", JavaValue::Int(0));
            heap.set_field(bais, "count", JavaValue::Int(bytes.len() as i32));

            let dis = heap.alloc_instance("java/io/DataInputStream");
            heap.set_field(dis, "in", JavaValue::Object(Some(bais)));
            dis
        };

        // 1. Valid Modified UTF-8 containing ASCII, non-ASCII (Russian 'Привет'), and null character (\u0000 -> 0xC0, 0x80)
        // String: "A\0Б"
        // In Modified UTF-8: 'A' (0x41), '\0' (0xC0, 0x80), 'Б' (0xD0, 0x91) -> 5 bytes total payload
        let mut payload = Vec::new();
        let utflen = 5u16;
        payload.extend_from_slice(&utflen.to_be_bytes());
        payload.push(0x41); // 'A'
        payload.push(0xC0);
        payload.push(0x80); // '\u0000'
        payload.push(0xD0);
        payload.push(0x91); // 'Б'

        let dis1 = make_dis(&payload, &mut heap);
        let res = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis1),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res.is_ok());
        let str_id = res.unwrap().unwrap().as_object().unwrap().unwrap();
        let decoded = heap.get_string_utf8(str_id).unwrap();
        assert_eq!(decoded, "A\0Б");

        // 2. Truncated payload -> throws EOFException
        // Declares 10 bytes, but only 3 bytes provided
        let mut trunc_payload = Vec::new();
        trunc_payload.extend_from_slice(&10u16.to_be_bytes());
        trunc_payload.extend_from_slice(b"abc");
        let dis2 = make_dis(&trunc_payload, &mut heap);
        let res2 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis2),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res2.is_err());
        assert!(res2.unwrap_err().contains("EXC:java/io/EOFException:"));

        // 3. Malformed Modified UTF-8 bytes -> throws UTFDataFormatException
        let mut bad_payload = Vec::new();
        bad_payload.extend_from_slice(&2u16.to_be_bytes());
        bad_payload.push(0xFF); // Invalid UTF-8 leading byte
        bad_payload.push(0xFF);
        let dis3 = make_dis(&bad_payload, &mut heap);
        let res3 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis3),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res3.is_err());
        assert!(res3
            .unwrap_err()
            .contains("EXC:java/io/UTFDataFormatException:"));
    }

    #[test]
    fn test_data_input_stream_read_byte_and_read_int_signs_endianness_and_eof() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        let make_dis = |bytes: &[u8], heap: &mut Heap| -> ObjectId {
            let b_arr = heap.alloc_array(ArrayData::Byte(bytes.iter().map(|&b| b as i8).collect()));
            let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
            heap.set_field(bais, "buf", JavaValue::Object(Some(b_arr)));
            heap.set_field(bais, "pos", JavaValue::Int(0));
            heap.set_field(bais, "count", JavaValue::Int(bytes.len() as i32));

            let dis = heap.alloc_instance("java/io/DataInputStream");
            heap.set_field(dis, "in", JavaValue::Object(Some(bais)));
            dis
        };

        // 1. readByte signedness: 0xFF must be -1, 0x80 must be -128, 0x7F must be 127
        let bytes = vec![0xFF, 0x80, 0x7F];
        let dis = make_dis(&bytes, &mut heap);

        let r1 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r1.as_int().unwrap(), -1);

        let r2 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r2.as_int().unwrap(), -128);

        let r3 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r3.as_int().unwrap(), 127);

        // EOF on readByte
        let r_eof = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(r_eof.is_err());
        assert!(r_eof.unwrap_err().contains("EXC:java/io/EOFException:"));

        // 2. readInt: Big-endian test [0x12, 0x34, 0x56, 0x78] = 0x12345678 (305419896)
        let int_bytes = vec![0x12, 0x34, 0x56, 0x78];
        let dis_int = make_dis(&int_bytes, &mut heap);
        let ri = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readInt",
            "()I",
            Some(dis_int),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(ri.as_int().unwrap(), 0x12345678);

        // 3. readInt EOF at each byte boundary (length 1, 2, 3 instead of 4)
        for partial_len in 0..4 {
            let partial = vec![0xAA; partial_len];
            let dis_p = make_dis(&partial, &mut heap);
            let r_p = NativeBridge::dispatch(
                "java/io/DataInputStream",
                "readInt",
                "()I",
                Some(dis_p),
                &[],
                &mut heap,
                &mut cl,
                &mut scheduler,
                &mut context,
                0,
            );
            assert!(
                r_p.is_err(),
                "readInt must fail with EOFException on partial byte length {}",
                partial_len
            );
            assert!(r_p.unwrap_err().contains("EXC:java/io/EOFException:"));
        }
    }

    #[test]
    fn test_direct_utils_create_image_overloads_and_validation() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // 1. createImage(width, height, ARGBcolor) -> creates mutable image filled with ARGB
        let w = 10;
        let h = 10;
        let argb: i32 = 0x7F112233; // alpha=0x7F, red=0x11, green=0x22, blue=0x33
        let res = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "(III)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Int(w), JavaValue::Int(h), JavaValue::Int(argb)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res.is_ok());
        let img_id = res.unwrap().unwrap().as_object().unwrap().unwrap();
        let img = context.images.get(&img_id).unwrap();
        assert!(
            img.is_mutable,
            "Image created via DirectUtils(w,h,argb) must be mutable"
        );
        assert_eq!(img.width, 10);
        assert_eq!(img.height, 10);
        // Check pixel format
        let expected_pixel = make_rgba(0x11, 0x22, 0x33, 0x7F);
        assert_eq!(img.pixels[0], expected_pixel);
        assert_eq!(img.pixels[99], expected_pixel);

        // 2. Negative dimensions throw IllegalArgumentException
        let bad_w = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "(III)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Int(-5), JavaValue::Int(10), JavaValue::Int(argb)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_w.is_err());
        assert!(bad_w
            .unwrap_err()
            .contains("EXC:java/lang/IllegalArgumentException:"));

        // 3. Array bounds error in createImage(byte[], offset, len) throws ArrayIndexOutOfBoundsException
        let raw_arr = heap.alloc_array(ArrayData::Byte(vec![0; 10]));
        let oob = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[
                JavaValue::Object(Some(raw_arr)),
                JavaValue::Int(5),
                JavaValue::Int(10),
            ], // 5 + 10 > 10
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(oob.is_err());
        assert!(oob
            .unwrap_err()
            .contains("EXC:java/lang/ArrayIndexOutOfBoundsException:"));
    }

    fn make_dummy_frame() -> j2me_core::vm::frame::Frame {
        j2me_core::vm::frame::Frame::new(
            "Test".to_string(),
            "run".to_string(),
            "()V".to_string(),
            std::sync::Arc::new(vec![
                j2me_core::vm::instruction::Instruction::Nop,
                j2me_core::vm::instruction::Instruction::Return,
            ]),
            1,
            1,
            Vec::new(),
            std::sync::Arc::new(std::collections::HashMap::new()),
        )
    }

    #[test]
    fn test_java_monitor_contract_fixtures_via_vm() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        let lock_obj = heap.alloc_instance("java/lang/Object");

        // Spawn Thread 1 (id=1) and Thread 2 (id=2)
        let f1 = make_dummy_frame();
        let f2 = make_dummy_frame();
        let t1 = scheduler.spawn("Worker-1", f1, None);
        let t2 = scheduler.spawn("Worker-2", f2, None);

        // 1. Thread 1 calls wait() without holding lock -> throws IllegalMonitorStateException!
        let bad_wait = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "()V",
            Some(lock_obj),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_wait.is_err());
        assert!(bad_wait
            .unwrap_err()
            .contains("EXC:java/lang/IllegalMonitorStateException:"));

        // 2. Thread 1 acquires lock
        assert!(scheduler.try_acquire_monitor(t1, lock_obj));

        // 3. Negative timeout throws IllegalArgumentException
        let bad_timeout = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "(J)V",
            Some(lock_obj),
            &[JavaValue::Long(-100)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_timeout.is_err());
        assert!(bad_timeout
            .unwrap_err()
            .contains("EXC:java/lang/IllegalArgumentException:"));

        // 4. Thread 1 calls wait(100ms) -> atomically enters wait_set and releases monitor
        let ok_wait = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "(J)V",
            Some(lock_obj),
            &[JavaValue::Long(100)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(ok_wait.is_ok());
        assert_eq!(scheduler.monitors.get(&lock_obj).unwrap().owner, None);
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Waiting { .. }
        ));

        // 5. Thread 2 acquires the released lock
        assert!(scheduler.try_acquire_monitor(t2, lock_obj));

        // 6. Thread 2 calls notify() -> Thread 1 moves to entry_set as Blocked, NOT Ready!
        let ok_notify = NativeBridge::dispatch(
            "java/lang/Object",
            "notify",
            "()V",
            Some(lock_obj),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            1,
        );
        assert!(ok_notify.is_ok());
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Blocked { .. }
        ));
        assert_eq!(scheduler.next_ready_thread_index(), Some(1)); // Only Thread 2 is ready

        // 7. Thread 2 releases lock -> Thread 1 re-acquires lock and transitions to Ready!
        assert!(scheduler.release_monitor(t2, lock_obj));
        assert_eq!(scheduler.monitors.get(&lock_obj).unwrap().owner, Some(t1));
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
    }
}
