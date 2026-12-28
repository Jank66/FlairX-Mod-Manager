// The end of the shape and glass shaders for an opaque window: ordinary
// blending, no alpha in the scene.

const SEE_THROUGH: bool = false;

struct Out {
    @location(0) color: vec4f,
};

@fragment
fn fs(in: VOut) -> Out {
    return done(drawn(in));
}

fn done(d: Drawn) -> Out {
    return Out(stored(d));
}

fn stored(d: Drawn) -> vec4f {
    return vec4f(d.color.rgb, d.cover);
}
