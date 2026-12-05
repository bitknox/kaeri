//! mpv's log lines as the app's log may hold them: every address cut to its scheme, host and port,
//! as the engine's log says one, since a stream's carries its signed token in its path or query.
//! The Android app's `MpvLog`, in Rust.

/// `https://cdn.example`, from `https://cdn.example/a/b.m3u8?token=...`: the scheme, the host and
/// the port, never the credentials, the path or the query. The model's, which the player log
/// cuts its lines with too.
pub fn address(url: &str) -> String {
    kaeri_model::bug_report::cut_address(url)
}

/// `text` with every address in it said as [`address`] says one. An address is a scheme and
/// `://`, and everything up to a space or a quote.
pub fn redacting(text: &str) -> String {
    kaeri_model::bug_report::cut_addresses(text)
}

/// What the renderer says when it gives up on a shader hook, as the engine's `HookDisabled`
/// takes it: the line, trimmed, when it is one. Only the renderers' own words: the engine
/// remembers a refused shader for the app's run, so a line that merely mentions them must not
/// count.
///
/// - libplacebo (`gpu-next`, Windows): "Failed executing hook <its DESC>, disabling".
/// - mpv's older renderer, which the render API (`vo=libmpv`, Linux) draws with as of mpv
///   0.41: "fragment shader compile log (status=0):", the GL compiler's errors following as
///   lines of their own; "vertex" and "compute" shaders' the same (C4F16 fails as compute).
///   It names no hook, so the engine puts it down to the chain's lead network (F78-linux).
///   A program whose shaders compiled can still fail to link: "shader link log (status=0):"
///   with the linker's error on the line (AniSD: "insufficient contiguous locations ... for
///   vertex shader input"), a failure of its own (F91-order). One that only says it links
///   "with uncompiled/unspecialized shader" is a compile failure told again, and is not
///   counted; the engine takes one per chain either way.
pub fn disabled_hook(text: &str) -> Option<String> {
    let line = text.trim();
    let placebo =
        line.starts_with("Failed") && line.contains("hook") && line.ends_with(", disabling");
    let gl = line.ends_with("shader compile log (status=0):");
    let link = line.starts_with("shader link log (status=0):")
        && !line.contains("linking with uncompiled");
    (placebo || gl || link).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_keeps_its_host_and_port_only() {
        assert_eq!(address("https://cdn.example/a/b.m3u8?token=secret"), "https://cdn.example");
        assert_eq!(address("http://user:pw@127.0.0.1:8123/m/x"), "http://127.0.0.1:8123");
        assert_eq!(address("/home/viewer/episode.mkv"), "a local file");
        assert_eq!(address("episode.mkv"), "an address");
    }

    #[test]
    fn every_address_in_a_line_is_cut() {
        let line = "Opening https://cdn.example/seg/1.ts?sig=abc failed, retrying \"http://b.example:81/x\"";
        assert_eq!(
            redacting(line),
            "Opening https://cdn.example failed, retrying \"http://b.example:81\""
        );
        assert_eq!(redacting("no address here"), "no address here");
        assert_eq!(
            redacting("[ffmpeg] hls: https://a.example/p"),
            "[ffmpeg] hls: https://a.example"
        );
        // A `://` with no scheme before it is left as it is.
        assert_eq!(redacting("odd ://thing"), "odd ://thing");
    }

    #[test]
    fn a_disabled_hook_is_told_by_its_words() {
        assert_eq!(
            disabled_hook("Failed executing hook ArtCNN, disabling\n").as_deref(),
            Some("Failed executing hook ArtCNN, disabling")
        );
        assert_eq!(
            disabled_hook("Failed executing hook ArtCNN C4F32 (Conv2D-1-ReLU), disabling")
                .as_deref(),
            Some("Failed executing hook ArtCNN C4F32 (Conv2D-1-ReLU), disabling")
        );
        assert_eq!(disabled_hook("Opening the file"), None);
        assert_eq!(disabled_hook("hook: disabling vsync for this display"), None);
        assert_eq!(disabled_hook("Failed loading hook script, not disabling anything"), None);
    }

    #[test]
    fn a_program_the_render_api_could_not_link_is_a_disabled_hook() {
        // F91-order: AniSD compiles on mpv's older renderer and fails to link, needing 17
        // vertex inputs; nothing else says so, and mpv aborts the app soon after.
        let anisd = "shader link log (status=0): error: insufficient contiguous locations \
                     available for vertex shader input 'vertex_texcoord15'";
        assert_eq!(disabled_hook(anisd).as_deref(), Some(anisd));
        // A link that went well says nothing at status=0.
        assert_eq!(disabled_hook("shader link log (status=1):"), None);
    }

    #[test]
    fn a_shader_the_render_api_could_not_compile_is_a_disabled_hook() {
        // As mpv 0.41's render API said it on Linux, a shader of the chain broken on purpose.
        assert_eq!(
            disabled_hook("fragment shader compile log (status=0):\n").as_deref(),
            Some("fragment shader compile log (status=0):")
        );
        assert_eq!(
            disabled_hook("compute shader compile log (status=0):").as_deref(),
            Some("compute shader compile log (status=0):")
        );
        assert_eq!(
            disabled_hook("vertex shader compile log (status=0):").as_deref(),
            Some("vertex shader compile log (status=0):")
        );
        // A shader that compiled logs its compiler's notes with status=1, at a lower level.
        assert_eq!(disabled_hook("fragment shader compile log (status=1):"), None);
        // The compiler's own lines, and the link that fails after it, are the same failure.
        assert_eq!(disabled_hook("0:35(1): error: syntax error, unexpected ERROR_TOK"), None);
        assert_eq!(
            disabled_hook(
                "shader link log (status=0): error: linking with uncompiled/unspecialized shader"
            ),
            None
        );
    }
}
