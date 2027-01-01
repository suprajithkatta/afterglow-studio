import type { PreviewPlaybackState } from "../types";

/** Local view of the shared host preview anchor, measured in monotonic milliseconds. */
export class PreviewClock {
  private state:PreviewPlaybackState;
  private anchorMs:number;
  constructor(initial:PreviewPlaybackState,private readonly duration:number,now=performance.now()) {
    this.state={...initial};this.anchorMs=now;
  }
  set(next:PreviewPlaybackState,now=performance.now()):void {
    this.state={...next};this.anchorMs=now;
  }
  position(now=performance.now()):number {
    const elapsed=this.state.playing?Math.max(0,now-this.anchorMs)/1000:0;
    const duration=this.duration>0?this.duration:36;
    const x=(Number.isFinite(this.state.positionSecs)?this.state.positionSecs:0)+elapsed;
    return ((x%duration)+duration)%duration;
  }
}
