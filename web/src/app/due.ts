//! When a guest shows a picture and plays a sound: as soon as they can while
//! nearly everything that comes is still on time, as src/lobby/due.rs has it.
//! All times are in microseconds.

/** How long things take is remembered for this many times this long. */
const SLICES = 20;
const SLICE = 500_000;
/** What is there this long before it is due is on time. */
const SPARE = 4_000;
/** For this long after the beginning nobody minds a jump. */
const SETTLE = 1_500_000;
/** Later on it moves by this much of the time that passes, which nobody hears
 *  in the sound, unless it is this much too soon or too late. */
const SLOW = 0.005;
const SOON = 15_000;
const LATE = 150_000;

/** Pictures and sound have one of these in common, and stay together. */
export class Due {
  /** The longest that something took in each slice, the latest last. The
   *  host's clock is another, and how far off it is counts as well. */
  private worst: number[] = [];
  private slice = 0;
  private began: number | null = null;
  /** Something with this stamp is due so much later by our clock. */
  after = 0;
  private moved = 0;
  /** Something with this stamp could be shown or played at `now`. */
  came(now: number, stamp: number): void {
    const took = now - stamp;
    if (this.began === null) this.began = this.slice = this.moved = now;
    if (!this.worst.length || now - this.slice >= SLICE) {
      this.slice = now;
      this.worst.push(took);
      if (this.worst.length > SLICES) this.worst.shift();
    }
    const last = this.worst.length - 1;
    this.worst[last] = Math.max(this.worst[last]!, took);
    const passed = Math.max(now - this.moved, 0);
    this.moved += passed;
    const by = this.wanted() - this.after;
    const most = passed * SLOW;
    if (now - this.began < SETTLE || by < -LATE || by >= SOON) this.after += by;
    else this.after += Math.max(-most, Math.min(by, most));
  }
  /** One slice may be worse than this. What happens once in ten seconds is no
   *  reason to be late all the time, and the first of all waited for the
   *  connection to get going. Where it stopped altogether, the slices beside
   *  that have some of it as well. */
  private wanted(): number {
    const most = Math.max(...this.worst);
    const at = this.worst.lastIndexOf(most);
    const but = (near: number) =>
      Math.max(...this.worst.filter((_, i) => Math.abs(i - at) > near));
    const [second, rest] = [but(0), but(1)];
    if (second === -Infinity) return SPARE + most;
    return SPARE + (rest !== -Infinity && most - rest > LATE ? rest : second);
  }
  at(stamp: number): number {
    return stamp + this.after;
  }
  /** What has this stamp is due at `now`. */
  stamp(now: number): number {
    return now - this.after;
  }
}
