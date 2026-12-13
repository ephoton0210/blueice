// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The interpreter's results on a corpus of shaders, compared with exact fingerprints
//! or numerical references for shaders that use platform math functions.
//! `BI_GOLDEN=print cargo test -p blueice-glsl --test corpus -- --nocapture` lists the
//! current fingerprints, for when a change is meant to alter a result.

mod common;

use blueice_glsl::interp::Machine;
use common::{compile, fingerprint, randomize_inputs, Entry, Rng, TestTextures, CORPUS, ROUNDS};

/// `(name, fingerprint)`, from the interpreter as it was before it was optimized.
const GOLDEN: &[(&str, u64)] = &[
    ("arithmetic", 0xa66c2030721b4f52),
    ("matrices", 0xa45dc4164a4b8be3),
    ("vector_builtins", 0x8e4c0378546b4013),
    ("control_flow", 0xc04ba144dbe07806),
    ("structs_and_arrays", 0x0639b2be8a7c2cf9),
    ("swizzles", 0x2acd2fdd9b83c5c6),
    ("vertex_like", 0xe53d25a45f5134c1),
    ("texturing", 0xd83dad2389b8a22e),
    ("integer_and_bool_vectors", 0x46a86c718071b37f),
];

#[test]
fn every_corpus_shader_compiles_and_runs() {
    for entry in CORPUS {
        let _ = fingerprint(entry);
    }
}

#[test]
fn corpus_results_match_their_references() {
    if std::env::var("BI_GOLDEN").is_ok() {
        for entry in CORPUS {
            println!(
                "        (\"{}\", 0x{:016x}),",
                entry.name,
                fingerprint(entry)
            );
        }
        return;
    }
    assert_eq!(
        GOLDEN.len() + 2,
        CORPUS.len(),
        "a corpus shader has no reference"
    );
    for entry in CORPUS {
        match entry.name {
            "float_builtins" => assert_numerical_reference(entry, float_builtins),
            "lighting" => assert_numerical_reference(entry, lighting),
            name => {
                let (_, expected) = GOLDEN
                    .iter()
                    .find(|(recorded, _)| *recorded == name)
                    .expect("each exact shader has a recorded fingerprint");
                assert_eq!(fingerprint(entry), *expected, "{name}: a result changed");
            }
        }
    }
}

fn assert_numerical_reference(entry: &Entry, expected: fn(&Machine<'_>) -> [[f32; 4]; 2]) {
    let program = compile(entry);
    let mut machine = Machine::new(&program, &TestTextures).unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ entry.name.len() as u64);
    for round in 0..ROUNDS {
        randomize_inputs(&mut machine, &mut rng);
        let expected = expected(&machine);
        machine.run_main().unwrap();
        for (name, expected) in ["o0", "o1"].into_iter().zip(expected) {
            let actual = machine.get_by_name(name).unwrap().floats().unwrap();
            assert_eq!(actual.len(), expected.len());
            for (lane, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
                // Rust's transcendental functions only specify numerical accuracy,
                // so compare every lane with its reference instead of hashing its bits.
                let tolerance = 32.0 * f32::EPSILON * expected.abs().max(1.0);
                assert!(
                    (actual - expected).abs() <= tolerance,
                    "{} round {round} {name}[{lane}]: {actual} differs from {expected} by more than {tolerance}",
                    entry.name,
                );
            }
        }
    }
}

fn input(machine: &Machine<'_>, name: &str) -> [f32; 4] {
    machine
        .get_by_name(name)
        .unwrap()
        .floats()
        .unwrap()
        .try_into()
        .unwrap()
}

fn float_builtins(machine: &Machine<'_>) -> [[f32; 4]; 2] {
    let [x, y, z, w] = input(machine, "u0");
    let [bx, by, bz, bw] = input(machine, "u1").map(|v| v.abs() + 0.1);
    let weight = ((w + 1.0) * 0.5).clamp(0.0, 1.0);
    let sign = if w == 0.0 { 0.0 } else { w.signum() };
    [
        [
            x.sin() + y.cos() * (z * 0.3).tan() + (x - 1.5 * (x / 1.5).floor()) + (x * 0.3).sinh(),
            (w * 0.5).exp() + y.min(z) + (y * 0.3).cosh(),
            bx.ln() + w.max(bx) + z.tanh(),
            by.powf(x * 0.5) + x.clamp(-0.5, 0.5) + ((w * 0.3).exp2() + by.log2()),
        ],
        [
            bz.sqrt() + (x * 0.75 + y * 0.25) + (x * 0.2).asin() + x.trunc(),
            bw.sqrt().recip() + f32::from(z >= 0.0) + (y * 0.2).acos() + y.round(),
            x.floor()
                + y.ceil()
                + weight * weight * (3.0 - 2.0 * weight)
                + z.atan2(bx)
                + z.round_ties_even(),
            (z - z.floor()) + sign + (x.to_radians() + y.to_degrees()) + w.atan() + w.abs(),
        ],
    ]
}

fn lighting(machine: &Machine<'_>) -> [[f32; 4]; 2] {
    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a.into_iter().zip(b).map(|(a, b)| a * b).sum()
    }

    fn normalize(v: [f32; 3]) -> [f32; 3] {
        let length = dot(v, v).sqrt();
        v.map(|component| component / length)
    }

    let [x, y, z, _] = input(machine, "u0");
    let p = [x, y, z];
    let [x, y, z, _] = input(machine, "u1");
    let n = normalize([x + 0.01, y + 0.01, z + 0.01]);
    let [x, y, z, _] = input(machine, "u2");
    let view = normalize([x + 0.01, y + 0.01, z + 0.01]);
    let base = input(machine, "u3").map(|channel| (channel.abs() * 0.5).powf(2.2));
    let mut lit = [0.0; 3];
    for i in [0.0, 1.0, 2.0, 3.0] {
        let light = normalize([i * 2.0 - 3.0 - p[0], 4.0 - p[1], i - 2.0 - p[2]]);
        let halfway = normalize(std::array::from_fn(|lane| light[lane] + view[lane]));
        let diffuse = dot(n, light).max(0.0);
        let specular = dot(n, halfway).max(0.0).powf(16.0 + 8.0 * i);
        for (total, color) in lit.iter_mut().zip([0.5 + 0.1 * i, 0.8 - 0.1 * i, 0.6]) {
            *total += color * (diffuse + 0.5 * specular);
        }
    }
    let fog = 1.0 - (-0.05 * 0.05 * dot(p, p) * std::f32::consts::LOG2_E).exp2();
    let amount = fog.clamp(0.0, 1.0);
    let [r, g, b] = std::array::from_fn(|lane| {
        let color = base[lane] * lit[lane] * (1.0 - amount) + [0.7, 0.8, 0.9][lane] * amount;
        (color / (color + 1.0)).powf(1.0 / 2.2)
    });
    [[r, g, b, 1.0], [lit[0], lit[1], lit[2], fog]]
}

#[test]
fn a_run_is_deterministic() {
    for entry in CORPUS {
        assert_eq!(fingerprint(entry), fingerprint(entry), "{}", entry.name);
    }
}

/// A fingerprint only protects what actually varies: every shader's outputs must differ from
/// one input set to the next, and be finite.
#[test]
fn every_corpus_shader_produces_varying_finite_outputs() {
    for entry in CORPUS {
        let program = compile(entry);
        let mut m = Machine::new(&program, &TestTextures).unwrap();
        let mut rng = common::Rng(0x1234_5678_9abc_def0);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..common::ROUNDS {
            randomize_inputs(&mut m, &mut rng);
            m.run_main().unwrap();
            let mut lanes = Vec::new();
            for out in ["o0", "o1"] {
                let values = m.get_by_name(out).unwrap().floats().unwrap();
                assert!(
                    values.iter().all(|x| x.is_finite()),
                    "{}: {out} = {values:?}",
                    entry.name
                );
                lanes.extend(values.iter().map(|x| x.to_bits()));
            }
            seen.insert(lanes);
        }
        assert!(
            seen.len() > common::ROUNDS / 2,
            "{}: only {} distinct outputs in {} runs",
            entry.name,
            seen.len(),
            common::ROUNDS
        );
    }
}
