//! A guest's side of a lobby: the connection to its host, and everyone else in
//! it as they are seen. src/ui/shell/lobby.rs is Veron's own.
import { type Matrix, Pose } from "../ui/geom.ts";
import type { Desktop } from "../ui/mod.ts";
import { heads, others, own } from "../ui/shell/lobby.ts";
import type { Hosted } from "../ui/shell/theater.ts";
import * as avatar from "./avatar.ts";
import { Stream } from "./stream.ts";
import { Voice } from "./voice.ts";
import { type FromGuest, PATH, type ToGuest, body, read, voice } from "./wire.ts";
import worklet from "./worklet.ts?worker&url";

/** Where we are goes out this often, in milliseconds. */
const OFTEN = 33;
/** Where it is kept whether their microphone is off. */
const MUTED = "muted";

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
      this.hears.welcome();
      this.hush(localStorage.getItem(MUTED) === "true", false);
    } else if ("lobby" in message) {
      this.room = message.lobby.room;
      lobby.members = message.lobby.members;
      this.voice.keep(new Set(lobby.members.map((p) => p.id)));
    } else if ("caption" in message) {
      lobby.said.push(message.caption);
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
  /** Tell the host where we are, and hear everyone from where they are. */
  update(time: number, hands: [Matrix | null, Matrix | null]): void {
    const { shell } = this.d;
    const { lobby, theater } = shell;
    const seat = Pose(own(this.d)).at;
    const within = (m: Matrix | null) => m && Pose(m).within(seat);
    if (time - this.told >= OFTEN && this.socket.readyState === WebSocket.OPEN) {
      this.told = time;
      const [left, right] = hands;
      this.socket.send(body({ head: within(shell.head), hands: [within(left), within(right)] }));
    }
    if (lobby.own === null) return;
    const room = theater.immersion.target() > 0 ? theater.room : theater.environment;
    this.voice.stand(
      shell.head ?? seat,
      new Map(heads(this.d).map(([person, head]) => [person.id, head])),
      // The real world has a sound of its own already.
      room === "Passthrough" ? null : room,
    );
    lobby.levels = this.voice.levels(lobby.own);
  }
  /** Where each part of everyone else stands. */
  people(): Matrix[][] {
    return others(this.d).flatMap(([person, seat]) => {
      const parts = avatar.pose(person.body);
      return parts ? [parts.map((m) => Pose(seat).then(m))] : [];
    });
  }
}
