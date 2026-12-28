// The end of the shape and glass shaders for a see-through window. The scene
// has an alpha channel, and how much a fragment takes away goes to the second
// blend source.

const SEE_THROUGH: bool = true;

struct Out {
    @location(0) @blend_src(0) color: vec4f,
    @location(0) @blend_src(1) cover: vec4f,
};

@fragment
fn fs(in: VOut) -> Out {
    return done(drawn(in));
}

fn done(d: Drawn) -> Out {
    return Out(d.color, vec4f(d.cover));
}

// Half resolution holds only insides, which cover completely.
fn stored(d: Drawn) -> vec4f {
    return d.color;
}
