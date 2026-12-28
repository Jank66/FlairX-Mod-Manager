//! What has to be ready before the first frame, on threads of its own while
//! the program starts: the GPU with its pipelines, and the fonts.

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Instant;

use crate::app::Options;
use crate::gpu::{Gpu, Renderer};
use crate::text::{self, TextEngine};

/// The GPU and the fonts on their way. Start it as early as possible and give
/// it to [`run_with`](crate::run_with).
pub struct Graphics {
    pub(crate) start: Instant,
    gpu: JoinHandle<Result<Ready, String>>,
    fonts: JoinHandle<(cosmic_text::fontdb::Database, f32)>,
}

/// A GPU that can draw into a window of the platform.
pub(crate) struct Ready {
    pub gpu: Gpu,
    pub renderer: Renderer,
    /// How long it took, in words.
    pub times: String,
}

/// Milliseconds since `t`.
pub(crate) fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}

impl Graphics {
    /// Uses `see_through` and `low_power` of `options`. Compiled shaders are
    /// kept in `shaders`, if the platform does not do that itself.
    pub fn prepare(options: &Options, shaders: Option<PathBuf>) -> Self {
        let (see_through, low_power) = (options.see_through, options.low_power);
        let start = Instant::now();
        Self {
            start,
            gpu: std::thread::spawn(move || {
                #[cfg(windows)]
                if let Some(dir) = shaders {
                    let _ = wgpu::hal::dx12::SHADER_STORE.set(Box::new(store::Shaders(dir)));
                }
                #[cfg(not(windows))]
                drop(shaders);
                Ready::new(see_through, low_power)
            }),
            fonts: std::thread::spawn(|| {
                let t = Instant::now();
                (text::system_fonts(), ms(t))
            }),
        }
    }

    /// Waits for the GPU.
    pub(crate) fn ready(gpu: JoinHandle<Result<Ready, String>>) -> Result<Ready, String> {
        gpu.join().unwrap_or_else(|_| Err("the graphics driver failed".into()))
    }

    pub(crate) fn split(self) -> (JoinHandle<Result<Ready, String>>, impl FnOnce() -> (TextEngine, f32)) {
        let fonts = self.fonts;
        (self.gpu, move || {
            let (db, ms) = fonts.join().unwrap_or_default();
            (TextEngine::with_fonts(db), ms)
        })
    }
}

impl Ready {
    fn new(see_through: bool, low_power: bool) -> Result<Self, String> {
        let t = Instant::now();
        let gpu = Gpu::new(Gpu::instance(see_through), None, low_power)?;
        let device = ms(t);
        let see_through = see_through && gpu.can_see_through();
        let t = Instant::now();
        // What nearly every window has; another one makes its own renderer.
        let renderer = Renderer::new(&gpu, wgpu::TextureFormat::Bgra8Unorm, see_through);
        let times = format!("device {device:.0}, pipelines {:.0}", ms(t));
        Ok(Self { gpu, renderer, times })
    }
}

/// Shaders compiled for DirectX 12, one file for each. The driver keeps what
/// it makes of them itself.
#[cfg_attr(not(windows), allow(dead_code))]
mod store {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::path::PathBuf;

    pub struct Shaders(pub PathBuf);

    /// Tells a file that is whole and made from this source.
    fn seal(source: &str, code: &[u8]) -> [u8; 8] {
        let mut h = DefaultHasher::new();
        (source, code).hash(&mut h);
        h.finish().to_le_bytes()
    }

    impl Shaders {
        pub fn read(&self, name: &str, source: &str) -> Option<Vec<u8>> {
            let file = std::fs::read(self.0.join(name)).ok()?;
            let (mark, code) = file.split_at_checked(8)?;
            (mark == seal(source, code)).then(|| code.to_vec())
        }

        pub fn write(&self, name: &str, source: &str, code: &[u8]) {
            // Another thread or program may write or read the same one.
            let new = self.0.join(format!("{name}.{}-{:?}", std::process::id(), std::thread::current().id()));
            let result = std::fs::create_dir_all(&self.0)
                .and_then(|()| std::fs::write(&new, [&seal(source, code)[..], code].concat()))
                .and_then(|()| std::fs::rename(&new, self.0.join(name)));
            if let Err(e) = result {
                log::warn!("cannot keep the shader {name}: {e}");
                let _ = std::fs::remove_file(new);
            }
        }
    }

    #[cfg(windows)]
    impl wgpu::hal::dx12::ShaderStore for Shaders {
        fn load(&self, name: &str, source: &str) -> Option<Vec<u8>> {
            self.read(name, source)
        }
        fn save(&self, name: &str, source: &str, code: &[u8]) {
            log::info!("compiled the shader {name}");
            self.write(name, source, code);
        }
    }

    #[test]
    fn shaders_come_back_only_for_their_source() {
        let dir = std::env::temp_dir().join(format!("rust-glass-shaders-{}", std::process::id()));
        let store = Shaders(dir.clone());
        assert_eq!(store.read("a", "source"), None);
        store.write("a", "source", b"code");
        assert_eq!(store.read("a", "source").as_deref(), Some(&b"code"[..]));
        assert_eq!(store.read("a", "other source"), None);
        let whole = std::fs::read(dir.join("a")).unwrap();
        for damaged in [&whole[..5], &whole[..10], &[&whole[..], b"x"].concat()] {
            std::fs::write(dir.join("a"), damaged).unwrap();
            assert_eq!(store.read("a", "source"), None);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
