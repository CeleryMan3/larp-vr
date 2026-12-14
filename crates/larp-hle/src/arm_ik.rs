//! First-person, render-only two-bone controller IK.
//! Quaternion helpers adapted from niansi12580/kestrel-next (GPL-3.0-or-later),
//! 021b70bb2b77b07370dcdbe8bb6bfc3242b89d3b, crates/kn-hle/src/arms.rs.
//! Palette layout, actor identification and hand axes follow the same project.
//! Calculate a complete change set before touching any model-space transforms.
use larp_gpu::vr::{self, GripSample};
use std::sync::{
    Mutex,
    atomic::{
        AtomicUsize,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use std::time::{Duration, Instant};

type Matrix = [[f32; 4]; 4];
type Bone = [f32; 12];
const PLAYER_SLOT: usize = 0x0ab5_6e38;
static BASE: AtomicUsize = AtomicUsize::new(0);
static INSTANCE: AtomicUsize = AtomicUsize::new(0);
static ACTOR: Mutex<Option<Frame>> = Mutex::new(None);
static DATA: AtomicUsize = AtomicUsize::new(0);
static SKELETON: AtomicUsize = AtomicUsize::new(0);
static PLAYER: AtomicUsize = AtomicUsize::new(0);

pub fn enable_for_title(base: usize) {
    BASE.store(base, Release);
}

#[derive(Clone, Copy)]
struct Target {
    wrist: V,
    rotation: Q,
}
#[derive(Clone, Copy)]
struct Frame {
    when: Instant,
    player: usize,
    instance: usize,
    body: Matrix,
    view: Matrix,
    targets: [Option<Target>; 2],
}

fn xyz(row: [f32; 4]) -> V {
    [row[0], row[1], row[2]]
}
fn world(row: [f32; 4]) -> V {
    let packed = row[3].to_bits();
    [
        row[0] + 32. * (packed as i16 as f32),
        row[1] + 32. * ((packed >> 16) as i16 as f32),
        row[2],
    ]
}
fn basis(m: Matrix) -> Option<[V; 3]> {
    let a = [xyz(m[0]), xyz(m[1]), xyz(m[2])];
    (a.iter().all(|&v| (0.94..1.06).contains(&length(v))) && dot(cross(a[0], a[1]), a[2]) > 0.90)
        .then_some(a)
}
fn convert(camera: Matrix, player: Matrix, grip: GripSample) -> Option<Target> {
    let [r, f, u] = basis(camera)?;
    let axes = basis(player)?;
    let origin = sub(world(camera[3]), world(player[3]));
    if !(0.0..2.75).contains(&length(origin)) {
        return None;
    }
    let local = |v: V| axes.map(|axis| dot(axis, v));
    let game = |v: V| add(scale(r, v[0]), sub(scale(u, v[1]), scale(f, v[2])));
    let ahead = unit(local(game(grip.forward)))?;
    let right = unit(cross(ahead, local(game(grip.up))))?;
    let up = cross(right, ahead);
    let rotation = qfrom_columns(ahead, up, right);
    let wrist = sub(local(add(origin, game(grip.offset))), scale(ahead, 0.07));
    (length(wrist) < 3.).then_some(Target { wrist, rotation })
}

// Copy only simple numeric types from our own mapped title. A stale player
// during a scene transition should skip this frame, not fault the camera.
fn read<T: Copy + Default>(at: usize) -> Option<T> {
    use windows_sys::Win32::System::{
        Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess,
    };
    if at < 65536 {
        return None;
    }
    let mut result = T::default();
    let mut n = 0;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as _,
            (&mut result as *mut T).cast(),
            size_of::<T>(),
            &mut n,
        )
    };
    (ok != 0 && n == size_of::<T>()).then_some(result)
}
fn capture(base: usize, cam: Matrix) -> Option<Frame> {
    let hands = vr::grip_samples()?;
    let player = read::<usize>(base.checked_add(PLAYER_SLOT)?)?;
    let instance = read::<usize>(player.checked_add(0x28)?)?;
    if instance < 65536 || player < 65536 {
        return None;
    }
    let body = read::<Matrix>(player.checked_add(0x40)?)?;
    let targets = hands.map(|h| h.and_then(|g| convert(cam, body, g)));
    targets.iter().any(Option::is_some).then_some(Frame {
        player,
        instance,
        body,
        view: cam,
        targets,
        when: Instant::now(),
    })
}
pub fn camera(cam: Matrix) {
    let base = BASE.load(Acquire);
    if base == 0 {
        return;
    }
    if vr::tracked_hands() == 0 && INSTANCE.load(Relaxed) == 0 {
        return;
    }
    let frame = if vr::tracked_hands() != 0 && crate::firstperson::on() && !vr::in_vehicle() {
        capture(base, cam)
    } else {
        None
    };
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    if vr::tracked_hands() != 0 && SAMPLES.fetch_add(1, Relaxed) % 180 == 0 {
        vr::log_msg(&format!(
            "vr: IK camera first_person={} on_foot={} tracking={} targets={:?} matched={} rendered={}",
            crate::firstperson::on(),
            !vr::in_vehicle(),
            vr::grip_samples().is_some(),
            frame.map(|f| f.targets.map(|t| t.is_some())),
            SKELETON.load(Relaxed) != 0,
            COUNT.load(Relaxed)
        ));
    }
    let player = frame.map_or(0, |x| x.player);
    let instance = frame.map_or(0, |x| x.instance);
    let mut current = ACTOR.lock().unwrap_or_else(|e| e.into_inner());
    if player != PLAYER.load(Relaxed) || instance != INSTANCE.load(Relaxed) {
        *WRISTS.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
        vr::set_visual_attachment(None);
        *BINDINGS.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
        *SOCKETS.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
        SKELETON.store(0, Release);
        DATA.store(0, Release);
    }
    *current = frame;
    PLAYER.store(player, Release);
    INSTANCE.store(instance, Release);
}
type V = [f32; 3];
type Q = [f32; 4];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> Option<V> {
    let n = length(a);
    (n > 1e-6 && n.is_finite()).then(|| scale(a, 1.0 / n))
}

/// Hamilton product `a b` (`b` first, then `a`).
fn qmul(a: Q, b: Q) -> Q {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}
fn qrot(q: Q, v: V) -> V {
    let u = [q[0], q[1], q[2]];
    let t = scale(cross(u, v), 2.0);
    add(add(v, scale(t, q[3])), cross(u, t))
}
fn qnorm(q: Q) -> Q {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3])
        .sqrt()
        .max(1e-9);
    q.map(|c| c / n)
}
/// The least turn taking direction `a` to `b`.
fn qbetween(a: V, b: V) -> Option<Q> {
    let (a, b) = (unit(a)?, unit(b)?);
    let c = cross(a, b);
    let w = 1.0 + dot(a, b);
    if w < 1e-5 {
        // Opposite: half a turn about any axis across.
        let axis = unit(cross(a, [1.0, 0.0, 0.0])).or_else(|| unit(cross(a, [0.0, 1.0, 0.0])))?;
        return Some([axis[0], axis[1], axis[2], 0.0]);
    }
    Some(qnorm([c[0], c[1], c[2], w]))
}
/// The turn whose matrix has columns `x y z` (orthonormal).
fn qfrom_columns(x: V, y: V, z: V) -> Q {
    let (m00, m11, m22) = (x[0], y[1], z[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (y[2] - z[1]) / s,
            (z[0] - x[2]) / s,
            (x[1] - y[0]) / s,
            0.25 * s,
        ]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [
            0.25 * s,
            (y[0] + x[1]) / s,
            (z[0] + x[2]) / s,
            (y[2] - z[1]) / s,
        ]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [
            (y[0] + x[1]) / s,
            0.25 * s,
            (z[1] + y[2]) / s,
            (z[0] - x[2]) / s,
        ]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [
            (z[0] + x[2]) / s,
            (z[1] + y[2]) / s,
            0.25 * s,
            (x[1] - y[0]) / s,
        ]
    };
    qnorm(q)
}
fn conj(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}

#[derive(Debug)]
struct Arm {
    joints: [usize; 3],
    members: Vec<(usize, usize)>,
}
type Rig = [Arm; 2];

// Finger branches identify the two wrists even if the hands cross.
fn discover(parents: &[i16]) -> Option<Rig> {
    let n = parents.len();
    let mut children = vec![Vec::new(); n];
    for (i, &p) in parents.iter().enumerate() {
        if p >= 0 && p as usize != i {
            children.get_mut(p as usize)?.push(i);
        }
    }
    let mut hands = (0..n).filter(|&i| {
        children[i]
            .iter()
            .filter(|&&j| children[j].iter().any(|&k| !children[k].is_empty()))
            .count()
            >= 4
    });
    let wrists = [hands.next()?, hands.next()?];
    if hands.next().is_some() {
        return None;
    }
    let mut visited = vec![false; n];
    let mut chain = |w: usize| -> Option<Arm> {
        let e = usize::try_from(parents[w]).ok()?;
        let s = usize::try_from(*parents.get(e)?).ok()?;
        let mut pending = vec![(s, 0)];
        let mut members = Vec::new();
        while let Some((i, part)) = pending.pop() {
            if *visited.get(i)? {
                return None;
            }
            visited[i] = true;
            let part = if i == w {
                2
            } else if i == e {
                1
            } else {
                part
            };
            members.push((i, part));
            pending.extend(children[i].iter().map(|&child| (child, part)));
        }
        Some(Arm {
            joints: [s, e, w],
            members,
        })
    };
    Some([chain(wrists[0])?, chain(wrists[1])?])
}

fn position(b: Bone) -> V {
    [b[4], b[5], b[6]]
}
fn orientation(b: Bone) -> Q {
    [b[0], b[1], b[2], b[3]]
}
fn valid(b: Bone) -> bool {
    b[..7].iter().all(|x| x.is_finite())
        && length(position(b)) < 8.
        && (0.8..1.2).contains(&b[..4].iter().map(|v| v * v).sum::<f32>())
}
fn distance(p: V, a: V, b: V) -> f32 {
    let v = sub(b, a);
    length(sub(
        sub(p, a),
        scale(v, (dot(sub(p, a), v) / dot(v, v).max(1e-6)).clamp(0., 1.)),
    ))
}

fn solve([s, e, w]: [V; 3], goal: V) -> Option<[V; 3]> {
    let a = length(sub(e, s));
    let b = length(sub(w, e));
    if ![a, b].iter().all(|x| (0.05..0.65).contains(x)) {
        return None;
    }
    let dir = unit(sub(goal, s))?;
    let reach = length(sub(goal, s));
    // Small shoulder excursion at full extension, never stretch a limb.
    // Let the shoulder retreat slightly when the animation pushes it
    // into the tracked wrist, keeping a minimum comfortable bend radius.
    let extension = (reach - a - b + 0.001).clamp(0., 0.12);
    let retreat = (0.42 * (a + b) - reach).clamp(0., 0.09);
    let shoulder = add(s, scale(dir, extension - retreat));
    let d = length(sub(goal, shoulder)).clamp((a - b).abs() + 0.001, a + b - 0.001);
    let pole = |v: V| unit(sub(v, scale(dir, dot(v, dir))));
    // A straight or folded animation has an unstable elbow plane.
    // Bias toward the actor's outside and down, independently of that clip.
    let side = if s[0] > 0. { 1. } else { -1. };
    let bend = pole([side * 0.62, -0.24, -1.]).or_else(|| pole([side, 0., 0.]))?;
    let along = (a * a + d * d - b * b) / (2. * d);
    let height = (a * a - along * along).max(0.).sqrt();
    Some([
        shoulder,
        add(shoulder, add(scale(dir, along), scale(bend, height))),
        add(shoulder, scale(dir, d)),
    ])
}

fn plan(
    rig: &Rig,
    poses: &[Bone],
    map: &[i16],
    targets: [Option<Target>; 2],
    wrists: &mut [Option<Wrist>; 2],
) -> Option<Vec<(usize, Bone)>> {
    let index = |i: usize| {
        usize::try_from(*map.get(i)?)
            .ok()
            .filter(|&v| v < poses.len())
    };
    let mut changes = Vec::new();
    let mut seen = vec![false; poses.len()];
    let mut sides = [false; 2];
    for arm in rig {
        let [s, e, w] = arm.joints;
        let joints = [poses[index(s)?], poses[index(e)?], poses[index(w)?]];
        if !joints.iter().copied().all(valid) {
            return None;
        }
        let old = joints.map(position);
        let side = usize::from(old[0][0] > 0.);
        if sides[side] {
            return None;
        }
        sides[side] = true;
        let Some(goal) = targets[side] else { continue };
        let new = solve(old, goal.wrist)?;
        let turns = [
            qbetween(sub(old[1], old[0]), sub(new[1], new[0]))?,
            qbetween(sub(old[2], old[1]), sub(new[2], new[1]))?,
            qmul(goal.rotation, conj(qnorm(orientation(joints[2])))),
        ];
        let mut wrist = Wrist {
            chain: old,
            from: old[2],
            to: new[2],
            rotation: goal.rotation,
            delta: turns[2],
            bones: [0; 64],
        };
        for &(i, mut part) in &arm.members {
            if part == 2 && i < 4096 {
                wrist.bones[i / 64] |= 1u64 << (i % 64);
            }
            let Some(idx) = index(i) else { continue };
            if seen[idx] {
                return None;
            }
            seen[idx] = true;
            let mut bone = poses[idx];
            if !valid(bone) {
                return None;
            }
            let p = position(bone);
            if part < 2 && i != s && i != e {
                part = usize::from(distance(p, old[1], old[2]) < distance(p, old[0], old[1]));
            }
            let rot = qnorm(qmul(turns[part], orientation(bone)));
            let pos = add(new[part], qrot(turns[part], sub(p, old[part])));
            bone[..4].copy_from_slice(&rot);
            bone[4..7].copy_from_slice(&pos);
            if !valid(bone) {
                return None;
            }
            changes.push((idx, bone));
        }
        wrists[side] = Some(wrist);
    }
    (!changes.is_empty()).then_some(changes)
}

fn region(at: usize, len: usize, write: bool) -> bool {
    use windows_sys::Win32::System::Memory::*;
    if at < 65536 || len == 0 {
        return false;
    }
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(at as _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0
        || info.State != MEM_COMMIT
        || info.Protect & (PAGE_GUARD | PAGE_NOACCESS) != 0
    {
        return false;
    }
    if write
        && info.Protect
            & (PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY)
            == 0
    {
        return false;
    }
    at.checked_add(len)
        .is_some_and(|end| end <= (info.BaseAddress as usize).saturating_add(info.RegionSize))
}

struct Cache {
    parents: Vec<i16>,
    rig: Rig,
}
static RIG: Mutex<Option<Cache>> = Mutex::new(None);
static BUSY: [Mutex<()>; 32] = [const { Mutex::new(()) }; 32];
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// Owns the rollback until the original skinning function returns.
#[must_use]
pub struct Restore {
    entries: Vec<(*mut Bone, Bone)>,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Restore {
    fn drop(&mut self) {
        for &(addr, value) in &self.entries {
            // SAFETY: same title call, same leased buffer, no retained pointer.
            unsafe {
                addr.write_unaligned(value);
            }
        }
    }
}

// SAFETY: supplied by a live palette call. No references to game data escape
// that call. Model transforms follow the local run, with a signed index map.
unsafe fn apply(s: usize, frame: Frame) -> Option<Restore> {
    let buffer = read::<usize>(s)?;
    let data = read::<usize>(s.checked_add(0x18)?)?;
    let bones = read::<i32>(s.checked_add(0x1d0)?)?;
    let model = read::<i32>(s.checked_add(0x1d8)?)?;
    if !(200..4096).contains(&bones) || !(bones..4096).contains(&model) || buffer % 4 != 0 {
        return None;
    }
    let guard = BUSY[(buffer >> 6) % BUSY.len()].try_lock().ok()?;
    let (n, m) = (bones as usize, model as usize);
    let parents = read::<usize>(data.checked_add(0x40)?)?;
    let first = buffer.checked_add(0x30 + m * 48)?;
    let table = first.checked_add(m * 48)?;
    if parents % 2 != 0
        || !region(parents, 2 * n, false)
        || !region(first, 48 * m, true)
        || !region(table, 2 * n, false)
    {
        return None;
    }
    // SAFETY: title owns these arrays throughout the callback. Counts, alignment
    // and committed ranges are validated. End all immutable borrows before writes.
    let mut wrists = [None, None];
    let changes = {
        let p = unsafe { std::slice::from_raw_parts(parents as *const i16, n) };
        let poses = unsafe { std::slice::from_raw_parts(first as *const Bone, m) };
        let indices = unsafe { std::slice::from_raw_parts(table as *const i16, n) };
        let mut cache = RIG.lock().unwrap_or_else(|e| e.into_inner());
        if cache.as_ref().is_none_or(|c| c.parents != p) {
            *cache = Some(Cache {
                parents: p.to_vec(),
                rig: discover(p)?,
            });
        }
        plan(
            &cache.as_ref()?.rig,
            poses,
            indices,
            frame.targets,
            &mut wrists,
        )?
    };
    let mut saved = Restore {
        entries: Vec::with_capacity(changes.len()),
        _guard: guard,
    };
    for (idx, next) in changes {
        let ptr = (first + idx * 48) as *mut Bone;
        // SAFETY: unique validated model-space indices, complete plan already staged.
        unsafe {
            saved.entries.push((ptr, ptr.read_unaligned()));
            ptr.write_unaligned(next);
        }
    }
    // Publish only from the same player rig used by the main render palette.
    if s == SKELETON.load(Acquire) {
        *WRISTS.lock().unwrap_or_else(|e| e.into_inner()) = wrists.map(|w| {
            w.map(|motion| Motion {
                motion,
                player: frame.player,
                body: frame.body,

                when: frame.when,
            })
        });
    }
    Some(saved)
}

fn primary(instance: usize, out: usize) -> bool {
    instance != 0 && matches!(out.checked_sub(instance), Some(0x268 | 0x2a8))
}

/// # Safety
/// Called only for a live title palette build. The returned guard must remain
/// on this thread until that build completes, then be dropped immediately.
pub unsafe fn before(s: usize, out: usize) -> Option<Restore> {
    if vr::tracked_hands() == 0 || s < 65536 {
        return None;
    }
    let instance = INSTANCE.load(Acquire);
    if instance == 0 {
        return None;
    }
    let main = primary(instance, out);
    let player = PLAYER.load(Acquire);
    let known = s == SKELETON.load(Acquire);
    // Fast reject for scene objects. Only accept secondary palettes with the
    // player's actual matrix pointer AND the primary rig's data pointer.
    if !main && !known {
        let data = DATA.load(Acquire);
        if data == 0
            || unsafe { ((s + 0x18) as *const usize).read_unaligned() } != data
            || unsafe { ((s + 8) as *const usize).read_unaligned() } != player.checked_add(0x40)?
        {
            return None;
        }
    }
    if !crate::firstperson::on() || vr::in_vehicle() || !vr::head_tracking_live() {
        return None;
    }
    let frame = (*ACTOR.lock().unwrap_or_else(|e| e.into_inner()))?;
    if frame.instance != instance
        || frame.player != player
        || frame.when.elapsed() >= Duration::from_millis(100)
    {
        return None;
    }
    let base = BASE.load(Acquire);
    if base == 0
        || read::<usize>(base.checked_add(PLAYER_SLOT)?)? != player
        || read::<usize>(player.checked_add(0x28)?)? != instance
    {
        return None;
    }
    let data = read::<usize>(s.checked_add(0x18)?)?;
    if main {
        SKELETON.store(s, Release);
        DATA.store(data, Release);
    } else if DATA.load(Acquire) != data {
        return None;
    }
    let guard = unsafe { apply(s, frame) }?;
    let count = COUNT.fetch_add(1, Relaxed);
    if count % 600 == 0 {
        vr::log_msg(&format!(
            "vr: skeletal IK active palettes={} left={} right={} changed_bones={}",
            count + 1,
            frame.targets[0].is_some(),
            frame.targets[1].is_some(),
            guard.entries.len()
        ));
    }
    Some(guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: V, b: V) {
        assert!(length(sub(a, b)) < 0.0001, "{a:?} != {b:?}");
    }
    fn identity() -> Matrix {
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 0.],
        ]
    }
    #[test]
    fn camera_and_player_sectors_and_rotation() {
        let mut cam = identity();
        cam[3] = [-15.9, 2., 1.6, f32::from_bits(1)];
        let mut player = identity();
        player[3] = [16., 2., 0., 0.];
        let grip = GripSample {
            offset: [0.2, -0.3, -0.4],
            forward: [0., 0., -1.],
            up: [0., 1., 0.],
        };
        let t = convert(cam, player, grip).unwrap();
        close(t.wrist, [0.3, 0.33, 1.3]);
        close(qrot(t.rotation, [1., 0., 0.]), [0., 1., 0.]);
        close(qrot(t.rotation, [0., 1., 0.]), [0., 0., 1.]);
        cam[0] = [0., 1., 0., 0.];
        cam[1] = [-1., 0., 0., 0.];
        close(convert(cam, player, grip).unwrap().wrist, [-0.23, 0.2, 1.3]);
        cam[3][0] = 100.;
        assert!(convert(cam, player, grip).is_none());
    }

    #[test]
    fn elbow_plane_survives_pose_switch() {
        for side in [-1., 1.] {
            let s = [0.19 * side, 0., 1.4];
            let w = [s[0], 0.4, 1.4];
            let goal = [s[0], 0.18, 1.4];
            let pose = |x| solve([s, [s[0] + x, 0.2, 1.4], w], goal).unwrap();
            let a = pose(-0.2);
            let b = pose(0.2);
            close(a[1], b[1]);
            close(a[2], goal);
            assert!(a[1][2] < s[2] && (a[1][0] - s[0]) * side > 0.);
            assert!(a[0][1] < 0.);
        }
    }

    #[test]
    fn proxy_requires_consecutive_distinct_poses() {
        let mut slot = None;
        let key = (1, 2, 3, 4);
        let start = Instant::now();
        let t = |n| start + Duration::from_millis(n);
        for _ in 0..10 {
            assert!(!confirmed(&mut slot, key, start));
        }
        assert!(!confirmed(&mut slot, key, t(20)));
        assert!(confirmed(&mut slot, key, t(40)));
        assert!(!confirmed(&mut slot, key, t(240)));
        assert!(!confirmed(&mut slot, key, t(260)));
        assert!(!confirmed(&mut slot, (1, 2, 5, 4), t(280)));
    }

    #[test]
    fn lengths_preserved_across_near_far_and_crossed_targets() {
        let old = [[0.2, 0., 1.3], [0.35, 0., 1.04], [0.25, 0.3, 1.12]];
        for i in -100..100 {
            let target = [i as f32 * 0.006, 0.3, 1.25];
            let new = solve(old, target).unwrap();
            for j in 0..2 {
                assert!(
                    (length(sub(old[j], old[j + 1])) - length(sub(new[j], new[j + 1]))).abs()
                        < 0.0001
                );
            }
            assert!(length(sub(new[0], old[0])) <= 0.12001);
            if length(sub(target, old[0])) < 0.7 {
                close(target, new[2]);
            }
        }
        assert!(solve(old, [f32::NAN; 3]).is_none());
        assert!(solve([[0.; 3]; 3], [1.; 3]).is_none());
    }

    const N: usize = 220;
    fn fixture() -> (Vec<i16>, Vec<Bone>) {
        let mut parent = vec![-1i16; N];
        let mut pose = vec![[0.; 12]; N];
        for b in &mut pose {
            b[3] = 1.;
            b[8..11].fill(1.);
        }
        for (s, sign) in [(1usize, -1.), (31, 1.)] {
            parent[s] = 0;
            parent[s + 1] = s as i16;
            parent[s + 2] = s as i16 + 1;
            pose[s][4..7].copy_from_slice(&[0.20 * sign, 0., 1.3]);
            pose[s + 1][4..7].copy_from_slice(&[0.30 * sign, 0., 1.0]);
            pose[s + 2][4..7].copy_from_slice(&[0.25 * sign, 0.3, 1.15]);
            for finger in 0..5 {
                for j in 0..3 {
                    let i = s + 3 + finger * 3 + j;
                    parent[i] = if j == 0 { s as i16 + 2 } else { (i - 1) as i16 };
                    pose[i][4..7].copy_from_slice(&[
                        0.25 * sign + 0.02 * (j + 1) as f32,
                        0.30,
                        1.15,
                    ]);
                }
            }
        }
        (parent, pose)
    }
    fn target(sign: f32) -> Target {
        Target {
            wrist: [0.1 * sign, 0.37, 1.25],
            rotation: qfrom_columns([0., 1., 0.], [0., 0., 1.], [1., 0., 0.]),
        }
    }
    #[test]
    fn refreshed_attachment_matches_new_palette_across_reach_limits() {
        let (parents, poses) = fixture();
        let rig = discover(&parents).unwrap();
        let map: Vec<i16> = (0..poses.len() as i16).collect();
        let pose = |goal| {
            let mut wrists = [None, None];
            plan(&rig, &poses, &map, [None, Some(goal)], &mut wrists).unwrap();
            wrists[1].take().unwrap()
        };
        let original = pose(target(1.));
        for i in 1..=60 {
            let angle = i as f32 * 0.017;
            let next = Target {
                wrist: [0.22, angle, 1.25],
                rotation: [0., 0., angle.sin(), angle.cos()],
            };
            let updated = original.refreshed(next).unwrap();
            let actual = pose(next);
            close(updated.to, actual.to);
            close(
                qrot(updated.delta, [1., 0., 0.]),
                qrot(actual.delta, [1., 0., 0.]),
            );
        }
    }

    #[test]
    fn binding_follows_actor_while_animation_lags() {
        let mut slot = None;
        let key = (1, 2, 3, 4, 5);
        let start = Instant::now();
        let mut w = Wrist {
            chain: [[0.; 3]; 3],
            from: [0.2, 0.4, 1.2],
            to: [0.1, 0.5, 1.3],
            delta: [0., 0., 0., 1.],
            rotation: [0., 0., 0., 1.],
            bones: [0; 64],
        };
        let mut prop = identity();
        prop[3] = [0.24, 0.4, 1.2, 0.];
        let first = Binding::place(&mut slot, key, start, &w, identity(), prop).unwrap();
        close(xyz(first[3]), [0.14, 0.5, 1.3]);
        // The source transform remains stationary as the player strafes.
        for n in 1..=60 {
            let mut actor = identity();
            actor[3][0] = n as f32 * 0.05;
            let now = start + Duration::from_millis(n * 16);
            let placed = Binding::place(&mut slot, key, now, &w, actor, prop).unwrap();
            close(xyz(placed[3]), [actor[3][0] + 0.14, 0.5, 1.3]);
        }
        let mut actor = identity();
        actor[0] = [0., 1., 0., 0.];
        actor[1] = [-1., 0., 0., 0.];
        actor[3][0] = 3.;
        w.rotation = qfrom_columns([0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]);
        let now = start + Duration::from_millis(980);
        let turned = Binding::place(&mut slot, key, now, &w, actor, prop).unwrap();
        close(xyz(turned[3]), [2.46, 0.1, 1.3]);
        close(xyz(turned[0]), [-1., 0., 0.]);
        assert!(!slot.as_ref().unwrap().fresh((1, 2, 9, 4, 5), now));
        assert!(
            !slot
                .as_ref()
                .unwrap()
                .fresh(key, now + Duration::from_millis(180))
        );
    }

    #[test]
    fn attachment_preserves_sector_and_offsets_on_a_rotated_actor() {
        let w = Wrist {
            chain: [[0.; 3]; 3],
            from: [0., 0., 1.],
            to: [0.1, 0., 1.2],
            rotation: [0., 0., 0., 1.],
            delta: qfrom_columns([0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]),
            bones: [0; 64],
        };
        let mut body = identity();
        body[0] = [0., 1., 0., 0.];
        body[1] = [-1., 0., 0., 0.];
        body[3] = [0., 0., 0., f32::from_bits(1)];
        let mut prop = identity();
        prop[3] = [32., 0.2, 1., 0.];
        let result = w.transform(body, prop).unwrap();
        close(world(result[3]), [31.8, 0.1, 1.2]);
        assert_eq!(result[3][3].to_bits(), 0);
        close(xyz(result[0]), [0., 1., 0.]);
        prop[3][0] = 0.;
        assert!(w.transform(body, prop).is_none());
    }

    #[test]
    fn one_hand_only_and_bad_maps() {
        let (mut parents, pose) = fixture();
        let rig = discover(&parents).unwrap();
        let mut indices = (0..N as i16).collect::<Vec<_>>();
        let t = [None, Some(target(1.))];
        let changes = plan(&rig, &pose, &indices, t, &mut [None, None]).unwrap();
        assert_eq!(changes.len(), 18);
        assert!(changes.iter().all(|(i, _)| *i >= 31));
        assert!(plan(&rig, &pose, &indices, [None, None], &mut [None, None]).is_none());
        indices[33] = -1;
        assert!(plan(&rig, &pose, &indices, t, &mut [None, None]).is_none());
        indices[33] = 32;
        assert!(plan(&rig, &pose, &indices, t, &mut [None, None]).is_none());
        parents[33] = 500;
        assert!(discover(&parents).is_none());
        assert!(!primary(0, 0x268));
        assert!(primary(0x10000, 0x102a8));
        assert!(!primary(0x10000, 0x102b0));
    }

    #[test]
    fn actual_palette_layout_reaches_and_restores_both_arms() {
        let (parents, pose) = fixture();
        let mut buffer = vec![[0f32; 12]; 2 * N + 1 + N.div_ceil(24)];
        buffer[N + 1..2 * N + 1].copy_from_slice(&pose);
        let table = buffer[2 * N + 1..].as_mut_ptr().cast::<i16>();
        for i in 0..N {
            unsafe { table.add(i).write(i as i16) }
        }
        let mut data = [0usize; 10];
        data[8] = parents.as_ptr() as usize;
        let mut skeleton = [0usize; 64];
        skeleton[0] = buffer.as_mut_ptr() as usize;
        skeleton[3] = data.as_ptr() as usize;
        skeleton[0x1d0 / 8] = N;
        skeleton[0x1d8 / 8] = N;
        let s = skeleton.as_ptr() as usize;
        let saved = buffer.clone();
        let frame = Frame {
            when: Instant::now(),
            player: 1,
            instance: 2,
            body: identity(),
            view: identity(),

            targets: [Some(target(-1.)), Some(target(1.))],
        };
        for _ in 0..4 {
            let guard = unsafe { apply(s, frame) }.unwrap();
            assert_eq!(guard.entries.len(), 36);
            assert!(unsafe { apply(s, frame) }.is_none());
            for (w, sign) in [(3, -1.), (33, 1.)] {
                let wrist = buffer[N + 1 + w];
                close(position(wrist), target(sign).wrist);
                close(qrot(orientation(wrist), [1., 0., 0.]), [0., 1., 0.]);
                close(
                    sub(position(buffer[N + 2 + w]), position(wrist)),
                    [0., 0.02, 0.],
                );
                assert_eq!(&wrist[7..], &pose[w][7..]);
            }
            assert_eq!(buffer[N + 1], saved[N + 1]);
            drop(guard);
            assert_eq!(buffer, saved);
        }
        // Exercise the complete palette callback in an isolated fake-head test process.
        if std::env::var_os("LARP_TEST_IK_CALLBACK").is_some() {
            let mut ped = [0usize; 32];
            ped[5] = 0x123400;
            let actor = ped.as_ptr() as usize;
            let base = std::ptr::addr_of!(actor) as usize - PLAYER_SLOT;
            let frame = Frame {
                when: Instant::now(),
                player: actor,
                instance: ped[5],
                ..frame
            };
            enable_for_title(base);
            INSTANCE.store(frame.instance, Release);
            PLAYER.store(actor, Release);
            *ACTOR.lock().unwrap() = Some(frame);
            crate::firstperson::set(true);
            vr::set_tracked_hands(1);
            let out = frame.instance + 0x268;
            assert!(unsafe { before(s, out + 8) }.is_none());
            for dst in [out, out + 0x40] {
                let guard = unsafe { before(s, dst) }.expect("player callback");
                assert_eq!(guard.entries.len(), 36);
                assert_ne!(saved, buffer);
                drop(guard);
                assert_eq!(saved, buffer);
            }
            // Simulate the title asking for a separate world transform after
            // the skinned palette has been restored to its animation.
            static RECORD: AtomicUsize = AtomicUsize::new(0);
            extern "system" fn lookup(_: u32) -> usize {
                RECORD.load(Acquire)
            }
            let mut record = [0u32; 100];
            RECORD.store(record.as_ptr() as usize, Release);
            let mut entity = [0u32; 64];
            entity[0x9c / 4] = 777;
            let mut prop = identity();
            prop[3] = [0.27, 0.3, 1.15, 0.];
            let draw = || {
                let mut result = prop;
                unsafe { attached(entity.as_ptr() as usize, &mut result, lookup) };
                result
            };
            record[0x148 / 4] = 33;
            record[0xa0 / 4] = 11;
            assert_eq!(draw(), prop); // unverified proxy
            assert_eq!(draw(), prop); // same draw
            for n in 1..=2 {
                let mut wrists = WRISTS.lock().unwrap();
                let right = wrists[1].as_mut().unwrap();
                right.when += Duration::from_millis(1);
                drop(wrists);
                if n == 1 {
                    assert_eq!(draw(), prop);
                } else {
                    close(xyz(draw()[3]), [0.1, 0.39, 1.25]);
                }
            }
            {
                let mut wrists = WRISTS.lock().unwrap();
                wrists[1].as_mut().unwrap().motion.to[2] += 0.15;
            }
            close(xyz(draw()[3]), [0.1, 0.39, 1.40]);
            {
                let mut wrists = WRISTS.lock().unwrap();
                wrists[1].as_mut().unwrap().motion.to[2] -= 0.15;
            }
            // Advance the camera and grip before the next skinning pass.
            // A stale palette must not delay the held model even one draw.
            let mut moved = frame;
            moved.when += Duration::from_millis(32);
            moved.body[3][0] = 0.18;
            moved.targets[1] = Some(Target {
                wrist: [0.27, 0.41, 1.32],
                rotation: [0., 0., 0., 1.],
            });
            *ACTOR.lock().unwrap() = Some(moved);
            let immediate = draw();
            close(xyz(immediate[3]), [0.47, 0.41, 1.32]);
            close(xyz(immediate[0]), [1., 0., 0.]);
            assert_eq!(immediate, draw()); // no accumulated root translation
            *ACTOR.lock().unwrap() = Some(frame);
            record[0x148 / 4] = 0xffff0021;
            assert_eq!(draw(), prop); // no socket
            record[0xa0 / 4] = 0;
            record[0x148 / 4] = 0;
            assert_eq!(draw(), prop); // body attachment
            record[0x148 / 4] = 33;
            std::hint::black_box(&record);
            let result = draw();
            close(xyz(result[3]), [0.1, 0.39, 1.25]);
            close(xyz(result[0]), [0., 1., 0.]);
            close(xyz(result[1]), [0., 0., 1.]);
            crate::firstperson::set(false);
            assert_eq!(draw(), prop);
            crate::firstperson::set(true);
            *ACTOR.lock().unwrap() = Some(Frame {
                targets: [frame.targets[0], None],
                ..frame
            });
            assert_eq!(draw(), prop);
            *ACTOR.lock().unwrap() = Some(frame);
            let mut other = skeleton;
            other[1] = 0;
            assert!(unsafe { before(other.as_ptr() as usize, 0x111111) }.is_none());
            vr::set_in_vehicle(true);
            assert!(unsafe { before(s, out) }.is_none());
            vr::set_in_vehicle(false);
            *ACTOR.lock().unwrap() = Some(Frame {
                when: Instant::now() - Duration::from_secs(1),
                ..frame
            });
            assert!(unsafe { before(s, out) }.is_none());
            assert_eq!(draw(), prop);
            vr::set_tracked_hands(0);
            assert!(unsafe { before(s, out) }.is_none());
            BASE.store(0, Release);
            INSTANCE.store(0, Release);
            assert_eq!(buffer, saved);
        }
        skeleton[0x1d8 / 8] = N - 1;
        assert!(unsafe { apply(skeleton.as_ptr() as usize, frame) }.is_none());
        assert_eq!(buffer, saved);
    }
}

// The title computes independent render matrices for held props. Reuse the
// solved wrist delta even after the animator's original palette is restored.
// Attachment layout from Kestrel Next 021b70b, kn-hle/src/aimtarget.rs.
#[derive(Clone)]
struct Wrist {
    chain: [V; 3],
    from: V,
    to: V,
    rotation: Q,
    delta: Q,
    bones: [u64; 64],
}
struct Motion {
    motion: Wrist,
    player: usize,
    body: Matrix,

    when: Instant,
}
static WRISTS: Mutex<[Option<Motion>; 2]> = Mutex::new([None, None]);
static PROP_COUNT: AtomicUsize = AtomicUsize::new(0);

fn skipped(reason: &'static str, bone: i16, owner: bool) {
    static SKIPS: AtomicUsize = AtomicUsize::new(0);
    let n = SKIPS.fetch_add(1, Relaxed);
    if n < 12 || n % 1200 == 0 {
        vr::log_msg(&format!(
            "vr: IK attachment skipped={reason} bone={bone} player_parent={owner}"
        ));
    }
}

// Confirm proxy sockets over distinct animation samples. Several draws
// of a single pose cannot establish ownership.
#[derive(Clone, Copy)]
struct Candidate {
    key: (usize, u32, u32, usize),
    seen: Instant,
    count: u8,
}
static SOCKETS: Mutex<[Option<Candidate>; 2]> = Mutex::new([None, None]);

fn confirmed(slot: &mut Option<Candidate>, key: (usize, u32, u32, usize), now: Instant) -> bool {
    if let Some(c) = slot {
        if c.key == key && now.saturating_duration_since(c.seen) < Duration::from_millis(150) {
            if now > c.seen {
                c.count = c.count.saturating_add(1);
                c.seen = now;
            }
            return c.count >= 3;
        }
    }
    *slot = Some(Candidate {
        key,
        seen: now,
        count: 1,
    });
    false
}

// Cache the attachment in wrist space, never in a previous world frame.
type SocketKey = (usize, u32, u32, usize, i16);
struct Binding {
    key: SocketKey,
    seen: Instant,
    local: [V; 4],
}
static BINDINGS: Mutex<[Option<Binding>; 2]> = Mutex::new([None, None]);

impl Binding {
    fn fresh(&self, key: SocketKey, now: Instant) -> bool {
        self.key == key && now.saturating_duration_since(self.seen) < Duration::from_millis(150)
    }

    fn place(
        slot: &mut Option<Self>,
        key: SocketKey,
        time: Instant,
        wrist: &Wrist,
        body: Matrix,
        mut rows: Matrix,
    ) -> Option<Matrix> {
        let axes = basis(body)?;
        let origin = world(body[3]);
        let world_dir = |v: V| {
            add(
                add(scale(axes[0], v[0]), scale(axes[1], v[1])),
                scale(axes[2], v[2]),
            )
        };
        if !slot.as_ref().is_some_and(|b| b.fresh(key, time)) {
            let posed = wrist.transform(body, rows)?;
            let relative = |v: V| qrot(conj(wrist.rotation), axes.map(|a| dot(a, v)));
            let offset = relative(sub(sub(world(posed[3]), origin), world_dir(wrist.to)));
            let local = [
                relative(xyz(posed[0])),
                relative(xyz(posed[1])),
                relative(xyz(posed[2])),
                offset,
            ];
            *slot = Some(Self {
                key,
                seen: time,
                local,
            });
        }
        let binding = slot.as_mut()?;
        binding.seen = time;
        let rotate = |v| world_dir(qrot(wrist.rotation, v));
        for i in 0..3 {
            rows[i][..3].copy_from_slice(&rotate(binding.local[i]));
        }
        let p = add(add(origin, world_dir(wrist.to)), rotate(binding.local[3]));
        let sector = sub(world(rows[3]), xyz(rows[3]));
        rows[3][..3].copy_from_slice(&sub(p, sector));
        rows.iter()
            .all(|row| row[..3].iter().all(|x| x.is_finite()))
            .then_some(rows)
    }
}

impl Motion {
    fn distance_from_animation(&self, rows: Matrix) -> Option<f32> {
        let axes = basis(self.body)?;
        let relative = sub(world(rows[3]), world(self.body[3]));
        Some(length(sub(
            axes.map(|a| dot(a, relative)),
            self.motion.from,
        )))
    }
}

impl Wrist {
    // Re-evaluate the same reach-limited pose as the skinning pass.
    // Rotate the stored animation delta too, so rebinding remains local.
    fn refreshed(&self, goal: Target) -> Option<Self> {
        let to = solve(self.chain, goal.wrist)?[2];
        let turn = qmul(goal.rotation, conj(self.rotation));
        Some(Self {
            to,
            rotation: goal.rotation,
            delta: qnorm(qmul(turn, self.delta)),
            ..self.clone()
        })
    }

    fn carries(&self, bone: usize) -> bool {
        bone < 4096 && self.bones[bone / 64] & (1u64 << (bone % 64)) != 0
    }
    fn transform(&self, body: Matrix, mut rows: Matrix) -> Option<Matrix> {
        let axes = basis(body)?;
        let to_model = |v: V| axes.map(|axis| dot(axis, v));
        let from_model = |v: V| {
            add(
                add(scale(axes[0], v[0]), scale(axes[1], v[1])),
                scale(axes[2], v[2]),
            )
        };
        let origin = world(body[3]);
        let p = to_model(sub(world(rows[3]), origin));
        let offset = sub(p, self.from);
        if !length(offset).is_finite() || length(offset) > 1.2 {
            return None;
        }
        let next = add(origin, from_model(add(self.to, qrot(self.delta, offset))));
        let sector = sub(world(rows[3]), xyz(rows[3]));
        rows[3][..3].copy_from_slice(&sub(next, sector));
        for row in &mut rows[..3] {
            let direction = from_model(qrot(self.delta, to_model(xyz(*row))));
            row[..3].copy_from_slice(&direction);
        }
        rows.iter()
            .all(|r| r[..3].iter().all(|x| x.is_finite()))
            .then_some(rows)
    }
}

/// # Safety
/// Called on the title's attachment thread with its verified record lookup,
/// a live entity, and a successfully populated world transform.
pub unsafe fn attached(entity: usize, out: *mut Matrix, lookup: extern "system" fn(u32) -> usize) {
    if vr::tracked_hands() == 0
        || entity < 65536
        || out.is_null()
        || !crate::firstperson::on()
        || vr::in_vehicle()
        || !vr::head_tracking_live()
    {
        return;
    }
    let player = PLAYER.load(Acquire);
    if player == 0 || INSTANCE.load(Acquire) == 0 {
        return;
    }
    static DRAWS: AtomicUsize = AtomicUsize::new(0);
    if DRAWS.fetch_add(1, Relaxed) == 0 {
        vr::log_msg("vr: IK attachment callback received first draw");
    }
    let rows = unsafe { out.read_unaligned() };
    let Some(frame) = *ACTOR.lock().unwrap_or_else(|e| e.into_inner()) else {
        return;
    };
    if frame.player != player
        || frame.when.elapsed() >= Duration::from_millis(100)
        || length(sub(world(frame.body[3]), world(rows[3]))) > 3.0
    {
        return;
    }
    let Some(handle) = read::<u32>(entity + 0x9c) else {
        return;
    };
    let record = lookup(handle);
    if record < 65536 {
        skipped("no-record", -1, false);
        return;
    }
    let Some(parent) = read::<u32>(record + 0xa0) else {
        return;
    };
    let Some(owner) = read::<u32>(player + 0x9c) else {
        return;
    };
    let direct = owner == parent;
    let Some(pair) = read::<u32>(record + 0x148) else {
        return;
    };
    let raw = pair as i16;
    let own = (pair >> 16) as i16;
    let Ok(bone) = usize::try_from(raw) else {
        skipped("no-bone", raw, direct);
        return;
    };
    let wrists = WRISTS.lock().unwrap_or_else(|e| e.into_inner());
    for (side, wrist) in wrists.iter().enumerate() {
        let Some(w) = wrist else { continue };
        if w.player != player
            || frame.targets[side].is_none()
            || w.when.elapsed() >= Duration::from_millis(100)
            || !w.motion.carries(bone)
        {
            continue;
        }
        // First-person arms can use a separate parent handle. Require the
        // exact hand subtree AND a model socket close to the animated
        // wrist, or a verified one-hop attachment back to our actor.
        let key = (player, parent, handle, bone, own);
        let mut bindings = BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
        let slot = &mut bindings[side];
        let bound = slot.as_ref().is_some_and(|b| b.fresh(key, w.when));
        let mut source = "player";
        if !direct {
            if parent == u32::MAX || parent == handle || owner == u32::MAX {
                skipped("invalid-parent", raw, false);
                return;
            }
            let link = lookup(parent);
            if link >= 65536 && link != record && read::<u32>(link + 0xa0) == Some(owner) {
                source = "child";
            } else if own >= 0 && bound {
                source = "bound";
            } else if own >= 0 && w.distance_from_animation(rows).is_some_and(|d| d < 0.18) {
                let mut slots = SOCKETS.lock().unwrap_or_else(|e| e.into_inner());
                if !confirmed(&mut slots[side], (player, parent, handle, bone), w.when) {
                    skipped("confirming-socket", raw, false);
                    return;
                }
                source = "socket";
            } else {
                skipped("unmatched-parent", raw, false);
                return;
            }
        }
        // Movement may have advanced since the palette callback. Resolve the
        // actor root now, keeping the solved pose in actor-local coordinates.
        let body = read::<Matrix>(player + 0x40)
            .filter(|b| basis(*b).is_some() && length(sub(world(b[3]), world(frame.body[3]))) < 1.5)
            .unwrap_or(frame.body);
        // Attachment evaluation can precede this frame's main palette.
        // Convert a newer grip in the camera's matching actor basis. Only
        // then apply the current root, so stick translation is applied once.
        let latest = vr::grip_sample_frame().and_then(|(stamp, hands)| {
            if stamp <= frame.when.max(w.when) {
                return None;
            }
            convert(frame.view, frame.body, hands[side]?)
        });
        let goal = latest.or_else(|| {
            if frame.when > w.when {
                frame.targets[side]
            } else {
                None
            }
        });
        let refreshed = goal.and_then(|target| w.motion.refreshed(target));
        let wrist = refreshed.as_ref().unwrap_or(&w.motion);
        let new = if own >= 0 {
            Binding::place(slot, key, w.when, wrist, body, rows)
        } else {
            wrist.transform(body, rows)
        };
        drop(bindings);
        if let Some(new) = new {
            unsafe {
                out.write_unaligned(new);
            }
            if side == 1 && own >= 0 {
                // Use the same view-space axis as the original model marker.
                if let (Some(axes), Some(axis)) = (basis(frame.view), unit(xyz(new[0]))) {
                    vr::set_visual_attachment(Some(axes.map(|a| dot(a, axis))));
                }
            }
            if PROP_COUNT.fetch_add(1, Relaxed) % 600 == 0 {
                vr::log_msg(&format!(
                    "vr: skeletal IK prop follows hand={side} bone={bone} source={source} palette_ms={} updated={} shift_mm={:.1}",
                    w.when.elapsed().as_millis(),
                    refreshed.is_some(),
                    length(sub(wrist.to, w.motion.to)) * 1000.
                ));
            }
        } else {
            skipped("transform", raw, direct);
        }
        return;
    }
    skipped("no-live-hand-bone", raw, direct);
}
