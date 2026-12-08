//! Emulator phase verification unit tests (SaveState, Sprite collision, M3G, ToneControl).

#[cfg(test)]
mod phase_verification_tests {
    use super::super::*;
    use crate::bridge::native_bridge::NativeBridge;
    use crate::m3d::{MascotUtil3D, Mat4, SoftwareRenderer3D, Vertex3D};
    use crate::media::wav::WavDecoder;
    use crate::midp::lcdui::image::Image;
    use j2me_core::heap::value::JavaValue;

    #[test]
    fn test_savestate_roundtrip_preserves_heap_fb_and_rms() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let str_id = emu.heap.alloc_string("SaveStateMarker");
        emu.class_loader
            .static_fields
            .entry("TestClass".to_string())
            .or_default()
            .insert("marker".to_string(), JavaValue::Object(Some(str_id)));
        emu.context.framebuffer[42] = 0xFF123456;
        if let Ok(store) = emu.context.rms.open("test_rms", true) {
            store.add_record(&[1, 2, 3, 4]);
        }

        let snapshot = emu.export_savestate();
        assert!(snapshot.starts_with(b"J2SS"));

        let mut emu2 = J2meEmulator::new(128, 128, 44100);
        assert!(emu2.import_savestate(&snapshot).is_ok());
        assert_eq!(emu2.context.screen_width, 240);
        assert_eq!(emu2.context.screen_height, 320);
        assert_eq!(emu2.context.framebuffer[42], 0xFF123456);
        let store2 = emu2
            .context
            .rms
            .stores
            .get("test_rms")
            .expect("RMS restored");
        assert_eq!(store2.get_record(1).unwrap(), &[1, 2, 3, 4]);
        let restored_ref = emu2
            .class_loader
            .static_fields
            .get("TestClass")
            .and_then(|m| m.get("marker"))
            .and_then(|v| v.as_object().ok())
            .flatten()
            .expect("Static field reference restored");
        assert_eq!(
            emu2.heap.get_string_utf8(restored_ref).as_deref(),
            Some("SaveStateMarker")
        );
    }

    #[test]
    fn test_sprite_pixel_level_and_bbox_collision() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let mut img1 = Image::new_mutable(4, 4);
        // Only pixel (3, 3) is opaque in img1
        img1.pixels.fill(0x00000000);
        img1.pixels[3 * 4 + 3] = 0xFFFF0000;
        let img1_id = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
        emu.context.images.insert(img1_id, img1);

        let mut img2 = Image::new_mutable(4, 4);
        // Only pixel (0, 0) is opaque in img2
        img2.pixels.fill(0x00000000);
        img2.pixels[0] = 0xFF00FF00;
        let img2_id = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
        emu.context.images.insert(img2_id, img2);

        let s1 = emu
            .heap
            .alloc_instance("javax/microedition/lcdui/game/Sprite");
        let s2 = emu
            .heap
            .alloc_instance("javax/microedition/lcdui/game/Sprite");

        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "<init>",
            "(Ljavax/microedition/lcdui/Image;)V",
            Some(s1),
            &[JavaValue::Object(Some(img1_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "<init>",
            "(Ljavax/microedition/lcdui/Image;)V",
            Some(s2),
            &[JavaValue::Object(Some(img2_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );

        // Place s2 at (1, 1): bounding boxes overlap ([0..4, 0..4] vs [1..5, 1..5]),
        // but opaque pixels (s1 at (3,3) vs s2 at (1,1)) do NOT overlap!
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "setPosition",
            "(II)V",
            Some(s2),
            &[JavaValue::Int(1), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );

        let bbox_hit = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(0)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(bbox_hit, Some(JavaValue::Int(1)));

        let pixel_hit = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(pixel_hit, Some(JavaValue::Int(0)));

        // Move s2 to (3, 3) so s2's (0,0) aligns with s1's (3,3)
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "setPosition",
            "(II)V",
            Some(s2),
            &[JavaValue::Int(3), JavaValue::Int(3)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        let pixel_hit2 = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(pixel_hit2, Some(JavaValue::Int(1)));
    }

    #[test]
    fn test_m3d_software_renderer_and_mascot_math() {
        let mut renderer = SoftwareRenderer3D::new(64, 64);
        renderer.set_viewport(0, 0, 64, 64);
        let mut fb = vec![0xFF000000u32; 64 * 64];
        renderer.clear_depth();

        let mvp = Mat4::identity();
        let v0 = Vertex3D {
            pos: [-0.5, -0.5, 0.0],
            uv: [0.0, 0.0],
            color: 0xFFFF0000,
        };
        let v1 = Vertex3D {
            pos: [0.5, -0.5, 0.0],
            uv: [1.0, 0.0],
            color: 0xFFFF0000,
        };
        let v2 = Vertex3D {
            pos: [0.0, 0.5, 0.0],
            uv: [0.5, 1.0],
            color: 0xFFFF0000,
        };
        renderer.draw_triangle(
            &mut fb, &v0, &v1, &v2, &mvp, None, true, true, 162, false,
        );
        // Center pixel (32, 32) must be colored red
        assert_eq!(fb[32 * 64 + 32], 0xFFFF0000);

        // Verify MascotCapsule fixed-point trig (4096 = 360 deg, 1024 = 90 deg)
        assert_eq!(MascotUtil3D::sin(0), 0);
        assert!((MascotUtil3D::sin(1024) - 4096).abs() <= 2);
        assert!((MascotUtil3D::cos(0) - 4096).abs() <= 2);
        assert_eq!(MascotUtil3D::sqrt(144), 12);
    }

    #[test]
    fn test_tone_control_sequence_decoder() {
        // VERSION 1 (-2, 1), TEMPO 30 (-3, 30), C4 (60, 8), E4 (64, 8)
        let seq: [i8; 8] = [-2, 1, -3, 30, 60, 8, 64, 8];
        let decoder = WavDecoder::parse_tone_sequence(&seq, 44100).expect("Valid tone sequence");
        assert!(decoder.samples.len() > 1000);
        assert!(decoder.samples.iter().any(|&s| s.abs() > 0.05));
    }
}
