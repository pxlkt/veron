//! A guest's side of a lobby: the connection to its host, and everyone else in
//! it as they are seen. src/ui/shell/lobby.rs is Veron's own.
import { type Matrix, Pose } from "../ui/geom.ts";
import type { Desktop } from "../ui/mod.ts";
import { place, stand } from "../ui/shell/lobby.ts";
import type { Hosted } from "../ui/shell/theater.ts";
import * as avatar from "./avatar.ts";
import { Stream } from "./stream.ts";
import { type Body, type FromGuest, PATH, type ToGuest, body, read } from "./wire.ts";

/** Where we are goes out this often, in milliseconds. */
const OFTEN = 33;
/** Others get this much of the way to where they are each second. */
const EASE = 16;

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
  private bodies = new Map<number, Body>();
  private seen = new Map<number, Body>();
  private told = 0;
  private left = false;
  constructor(
    private d: Desktop,
    context: AudioContext,
    name: string,
    password: string,
    private hears: Hears,
  ) {
    this.film = new Stream(context);
    const at = new URL(PATH, location.href);
    at.protocol = at.protocol === "https:" ? "wss:" : "ws:";
    this.socket = new WebSocket(at);
    this.socket.binaryType = "arraybuffer";
    this.socket.onopen = () => this.say({ join: { name, password } });
    this.socket.onmessage = ({ data }) => {
      if (typeof data === "string") this.hear(JSON.parse(data));
      else {
        const media = read(data);
        if (media && "bodies" in media) this.bodies = media.bodies;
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
    } else if ("lobby" in message) {
      this.room = message.lobby.room;
      lobby.players = message.lobby.players;
    } else this.end(message.refused === "full" ? "The lobby is full" : "The password is another");
  }
  private end(why: string): void {
    if (this.left) return;
    this.left = true;
    this.socket.close();
    this.film.close();
    Object.assign(this.d.shell.lobby, { own: null, players: [] });
    this.hears.over(why);
  }
  leave(): void {
    this.end("");
  }
  sit(seat: number): void {
    this.say({ seat });
  }
  /** Tell the host where we are, and bring the others on their way. */
  update(time: number, since: number, hands: [Matrix | null, Matrix | null]): void {
    const { shell } = this.d;
    const own = Pose(stand(place(this.d), this.d, shell.theater.seat[0].seat, 0)).at;
    const within = (m: Matrix | null) => m && Pose(m).within(own);
    if (time - this.told >= OFTEN && this.socket.readyState === WebSocket.OPEN) {
      this.told = time;
      const [left, right] = hands;
      this.socket.send(body({ head: within(shell.head), hands: [within(left), within(right)] }));
    }
    const k = 1 - Math.exp(-since * EASE);
    const toward = (from: Matrix | null | undefined, to: Matrix | null) =>
      from && to ? Pose(from).blend(to, k) : to;
    this.seen = new Map(
      [...this.bodies].map(([id, { head, hands }]) => {
        const from = this.seen.get(id);
        const [left, right] = hands;
        const now: Body = {
          head: toward(from?.head, head),
          hands: [toward(from?.hands[0], left), toward(from?.hands[1], right)],
        };
        return [id, now];
      }),
    );
  }
  /** Where each part of everyone else stands. */
  people(): Matrix[][] {
    const { own, players } = this.d.shell.lobby;
    const room = place(this.d);
    const me = players.findIndex((p) => p.id === own);
    return players.flatMap(({ id, seat }, i) => {
      const them = id === own ? undefined : this.seen.get(id);
      const parts = them && avatar.pose(them);
      if (!parts) return [];
      const at = Pose(stand(room, this.d, seat, i - me));
      return [parts.map((m) => at.then(m))];
    });
  }
}
