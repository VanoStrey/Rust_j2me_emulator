//! Zero-allocation inline fast paths for `javax/microedition/media/*` hot queries.

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use j2me_core::heap::object::ObjectId;
use j2me_core::heap::value::JavaValue;

impl NativeBridge {
    #[inline(always)]
    pub(in crate::bridge) fn dispatch_inline_media(
        class_name: &str,
        method_name: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        context: &VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if class_name == "javax/microedition/media/Player" && method_name == "getState" && args.is_empty() {
            let state = receiver
                .and_then(|r| context.players.get(&r))
                .map(|p| p.state)
                .unwrap_or(crate::media::manager::STATE_UNREALIZED);
            return Some(Ok(Some(JavaValue::Int(state))));
        }
        None
    }
}
