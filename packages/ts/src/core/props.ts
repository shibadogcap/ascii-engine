import { clamp } from "./math";
import { depthForZ, type PropRenderContext, type PropUpdateContext, type SceneProp } from "./scene";

export interface RollingBall {
  active: boolean;
  x: number;
  z: number;
  h: number;
  vx: number;
  vz: number;
  vh: number;
  age: number;
  caughtBy: number | null;
  presented: boolean;
}

export class BallProp implements SceneProp {
  readonly kind = "ball";
  active = false;
  x = 0.5;
  z = 0.5;
  h = 0;
  vx = 0;
  vz = 0;
  vh = 0;
  age = 0;
  caughtBy: number | null = null;
  presented = false;

  reset(): void {
    this.active = false;
    this.caughtBy = null;
    this.presented = false;
  }

  toss(targetX: number, targetZ: number): void {
    const tx = clamp(targetX, 0.1, 0.9);
    const tz = clamp(targetZ, 0.12, 0.88);
    const startX = clamp(0.5 + (tx - 0.5) * 0.35, 0.2, 0.8);
    const startZ = 0.98;
    const flightT = 0.52;
    const gravity = 1.65;
    const startH = 0.16;

    this.active = true;
    this.x = startX;
    this.z = startZ;
    this.h = startH;
    this.vx = (tx - startX) / flightT;
    this.vz = (tz - startZ) / flightT;
    this.vh = (0.5 * gravity * flightT * flightT - startH) / flightT;
    this.age = 0;
    this.caughtBy = null;
    this.presented = false;
  }

  kick(vx: number, vz: number, vh = 0.34): void {
    if (!this.active) return;
    this.caughtBy = null;
    this.presented = false;
    this.vx = vx;
    this.vz = vz;
    this.vh = vh;
    this.age = 0;
  }

  update(ctx: PropUpdateContext): void {
    if (!this.active) return;
    const dt = ctx.dt;
    this.age += dt;

    if (this.caughtBy !== null) {
      const attach = ctx.getHolderAttachPoint(this.caughtBy);
      if (attach) {
        this.x = attach.x;
        this.z = attach.z;
        this.h = attach.h;
      }
      return;
    }

    this.vh -= 1.65 * dt;
    this.x += this.vx * dt;
    this.z += this.vz * dt;
    this.h += this.vh * dt;

    if (this.x < 0.08) {
      this.x = 0.08;
      this.vx = Math.abs(this.vx) * 0.55;
    } else if (this.x > 0.92) {
      this.x = 0.92;
      this.vx = -Math.abs(this.vx) * 0.55;
    }
    if (this.z < 0.08) {
      this.z = 0.08;
      this.vz = Math.abs(this.vz) * 0.55;
    } else if (this.z > 0.94) {
      this.z = 0.94;
      this.vz = -Math.abs(this.vz) * 0.55;
    }

    if (this.h <= 0) {
      this.h = 0;
      this.vh = Math.abs(this.vh) * 0.48;
      const drag = Math.exp(-3.4 * dt);
      this.vx *= drag * 0.72;
      this.vz *= drag * 0.72;
      if (this.vh < 0.045) this.vh = 0;
    }

    if (this.age > 14) {
      this.active = false;
    }
  }

  render(ctx: PropRenderContext): void {
    if (!this.active) return;
    const { writeCell, viewport, space, lighting } = ctx;
    const { cssW, cssH, cellW, cellH, offsetX, offsetY } = viewport;

    const sx = this.x * cssW;
    const groundY = space.zToScreenY(this.z, cssH);
    const ballY = groundY - this.h * cssH;

    const col = Math.round((sx - offsetX) / cellW - 0.5);
    const row = Math.round((ballY - offsetY) / cellH - 0.5);
    const gRow = Math.round((groundY - offsetY) / cellH - 0.5);
    const sh = lighting.shadow;
    const bc = lighting.ball;

    if (this.caughtBy !== null) {
      writeCell(col, row, "@", bc.r, bc.g, bc.b, 0.5);
      if (this.z >= 0.35) {
        writeCell(col + 1, row, ")", bc.r, bc.g, bc.b, 0.5);
      }
      return;
    }

    const ballDepth = depthForZ(this.z) + 0.5;
    if (this.z < 0.32) {
      writeCell(col, gRow, ".", sh.r, sh.g, sh.b, 70);
      writeCell(col, row, "o", bc.r, bc.g, bc.b, ballDepth);
      return;
    }

    if (this.h < 0.08) {
      writeCell(col - 1, gRow, ".", sh.r, sh.g, sh.b, 70);
      writeCell(col, gRow, ":", sh.r, sh.g, sh.b, 70);
      writeCell(col + 1, gRow, ".", sh.r, sh.g, sh.b, 70);
    } else {
      writeCell(col, gRow, ".", sh.r, sh.g, sh.b, 70);
    }

    writeCell(col - 1, row, "(", bc.r, bc.g, bc.b, ballDepth);
    writeCell(col, row, this.z > 0.62 ? "@" : "o", bc.r, bc.g, bc.b, ballDepth);
    writeCell(col + 1, row, ")", bc.r, bc.g, bc.b, ballDepth);
  }
}
