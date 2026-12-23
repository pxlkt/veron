//! A guest's side of a lobby: the connection to its host, and everyone else in
//! it as they are seen. src/ui/shell/lobby.rs is Veron's own.
import { needs } from "../avatar/folder.ts";
import { type Bytes, type Look, sameParts } from "../avatar/mod.ts";
import { type World, soundsOf } from "../ui/environment.ts";
import { type Matrix, Pose } from "../ui/geom.ts";
import type { Desktop } from "../ui/mod.ts";
import { heads, own as seat, place as placeOf } from "../ui/shell/lobby.ts";
import type { Body } from "../ui/shell/tags.ts";
import type { Hosted } from "../ui/shell/theater.ts";
import { Stream } from "./stream.ts";
import { Voice } from "./voice.ts";
import { AVATAR, type FromGuest, PATH, type ToGuest, body, read, voice } from "./wire.ts";
import * as wardrobe from "./wardrobe.ts";
import worklet from "./worklet.ts?worker&url";

/** Where we are goes out this often, in milliseconds. */
const OFTEN = 33;
/** Where it is kept whether their microphone is off. */
const MUTED = "muted";
/** What the parts of each room sound like, as `name` in
 *  src/lobby/voice/acoustics.rs has them. A file says so itself. */
const SOUNDS: Partial<Record<World, string[]>> = {
  Cinema: ["Cinema"],
  Penthouse: ["Deck", "Living", "Bedroom"],
  Lake: ["Lake", "Cabin"],
};
/** A file of our avatar is sent again after this many milliseconds, longer each
 *  time, this many times. */
const AGAIN = 500;
const TRIES = 6;
/** A host that has not taken something in is told again after this long. */
const HOLDS = 2000;

export interface Hears {
  /** We are in. */
  welcome(): void;
  /** It is over, or never began, and why. */
  over(why: string): void;
}
export class Lobby {
  readonly film: Stream;
  /** What the host has chosen. */
  room: Hosted | null = null;
  private socket: WebSocket;
  private voice: Voice;
  private told = 0;
  private left = false;
  /** How everyone sees us, and what of it the host has got. */
  private shown: Look | null = null;
  private brought = new Set<string>();
  /** What we last told the host that we have on, and when. */
  private held: { item: number | null; at: number } | null = null;
  constructor(
    private d: Desktop,
    context: AudioContext,
    name: string,
    password: string,
    private hears: Hears,
  ) {
    const ready = context.audioWorklet.addModule(worklet);
    this.film = new Stream(context, ready, (what) => this.say(what));
    this.voice = new Voice(
      context,
      ready,
      (said) => {
        if (this.socket.readyState === WebSocket.OPEN) this.socket.send(voice(said));
      },
      () => this.hush(true, true),
    );
    const at = new URL(PATH, location.href);
    at.protocol = at.protocol === "https:" ? "wss:" : "ws:";
    this.socket = new WebSocket(at);
    this.socket.binaryType = "arraybuffer";
    this.socket.onopen = () => this.say({ join: { name, password } });
    this.socket.onmessage = ({ data }) => {
      if (typeof data === "string") this.hear(JSON.parse(data));
      else {
        const media = read(data);
        if (media && "bodies" in media) {
          this.d.shell.lobby.bodies = media.bodies;
          // They come even while nothing is drawn or played.
          this.film.advance();
        } else if (media && "voice" in media) this.voice.hear(media.id, media.voice);
        else if (media) this.film.take(media);
      }
    };
    this.socket.onclose = () => this.end("The lobby has closed");
  }
  private say(what: FromGuest): void {
    if (this.socket.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(what));
  }
  private hear(message: ToGuest): void {
    const { lobby } = this.d.shell;
    if ("welcome" in message) {
      lobby.own = message.welcome;
      lobby.fetch = async (sum) => {
        const got = await fetch(AVATAR + sum);
        if (!got.ok) throw new Error("an avatar is still on its way");
        return new Uint8Array(await got.arrayBuffer());
      };
      this.hears.welcome();
      this.hush(localStorage.getItem(MUTED) === "true", false);
    } else if ("lobby" in message) {
      this.room = message.lobby.room;
      lobby.members = message.lobby.members;
      this.voice.keep(new Set(lobby.members.map((p) => p.id)));
    } else if ("caption" in message) {
      lobby.said.push(message.caption);
    } else if ("gift" in message) {
      const { closet } = this.d.shell.dressing;
      const from = lobby.members[0]?.name ?? "";
      if (lobby.fetch) closet.lend(message.gift, lobby.fetch, from).catch(console.error);
    } else this.end(message.refused === "full" ? "The lobby is full" : "The password is another");
  }
  private end(why: string): void {
    if (this.left) return;
    this.left = true;
    this.socket.close();
    this.film.close();
    this.voice.close();
    Object.assign(this.d.shell.lobby, {
      own: null,
      members: [],
      bodies: new Map(),
      levels: new Map(),
      said: [],
      fetch: null,
    });
    this.hears.over(why);
  }
  leave(): void {
    this.end("");
  }
  sit(seat: number): void {
    this.say({ seat });
  }
  /** Turn our microphone on or off, for now and the next time. */
  mute(muted: boolean): void {
    localStorage.setItem(MUTED, `${muted}`);
    this.hush(muted, false);
  }
  /** `silent` if there is none. */
  private hush(muted: boolean, silent: boolean): void {
    Object.assign(this.d.shell.lobby, { muted, silent });
    this.voice.mute(muted);
    this.say({ muted });
  }
  /** Have everyone see this on us, of what the room has. */
  private hold(item: number | null, time: number): void {
    const { members, own } = this.d.shell.lobby;
    const me = members.find((p) => p.id === own);
    // Again after a while, should the host have been elsewhere by then.
    if (!me || (me.item ?? null) === item) return;
    if (this.held?.item === item && time - this.held.at < HOLDS) return;
    this.held = { item, at: time };
    this.say({ item });
  }
  /** Have everyone see us as we have dressed. */
  private dress(): void {
    const { closet } = this.d.shell.dressing;
    const look = closet.shown();
    if (JSON.stringify(look) === JSON.stringify(this.shown)) return;
    this.say({ look });
    // They have what was brought to them until we wear another.
    if (this.shown && !sameParts(this.shown.parts, look.parts)) this.brought.clear();
    this.shown = look;
    const { avatar } = closet;
    wardrobe.note(closet.keeps());
    if (!Object.keys(look.parts).length || avatar.theirs) return;
    for (const name of needs(avatar.folder, look.worn)) {
      if (this.brought.has(name)) continue;
      this.brought.add(name);
      void avatar.get(name).then((bytes) => this.bring(avatar.parts[name]!, bytes));
    }
  }
  private async bring(sum: string, body: Bytes): Promise<void> {
    for (let i = 1; i <= TRIES && !this.left; i++) {
      const put = await fetch(AVATAR + sum, { method: "PUT", body }).catch(() => null);
      if (put?.ok) return;
      await new Promise((done) => setTimeout(done, AGAIN * i));
    }
    if (!this.left) console.error("a file of the avatar did not get to the host");
  }
  /** Tell the host where we are, and hear everyone from where they are. */
  update(time: number, own: Body): void {
    const { shell } = this.d;
    const { lobby, theater } = shell;
    if (time - this.told >= OFTEN && this.socket.readyState === WebSocket.OPEN) {
      this.told = time;
      this.socket.send(body(own));
    }
    if (lobby.own === null) return;
    this.dress();
    this.hold(theater.item(), time);
    // Without a room nothing answers.
    const parts = theater.immersion.target() > 0 ? (soundsOf(theater.room) ?? SOUNDS[theater.room] ?? []) : [];
    // As far as it is in the room, whatever size we are.
    const frame = placeOf(this.d)?.[1] ?? seat(this.d);
    const within = (m: Matrix) => Pose(Pose(m).within(frame)).squared();
    this.voice.stand(
      within(shell.head ?? seat(this.d)),
      new Map(heads(this.d).map(([person, head]) => [person.id, within(head)])),
      parts[theater.part(this.d.now)] ?? null,
      (id) => lobby.gain(id),
    );
    lobby.levels = this.voice.levels(lobby.own);
  }
}
