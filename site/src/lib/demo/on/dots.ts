import one from "./dots-1x.png?url";
import two from "./dots-2x.png?url";
import three from "./dots-3x.png?url";
import { ATLAS } from "./atlas.ts";


const SHEETS: Record<(typeof ATLAS.scales)[number], string> = { 1: one, 2: two, 3: three };
const PULSE_MS = 1400;
const SEED = 20_240_517;
const SPREAD = 0.1;
const WINDOW_MS = 6000;
const ALPHA = 0.3;
const STRIDE = 5;

export type Painter = { tint(color: string): void; draw?(ms: number): void; dispose?(): void };

function mulberry(state: number): () => number {
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function field(width: number, height: number): Float32Array {
  const random = mulberry(SEED);
  const cols = Math.max(1, Math.floor(width / ATLAS.pitch));
  const offset = (width - (cols - 1) * ATLAS.pitch) / 2;
  const rows = Math.max(1, Math.floor((height - offset) / ATLAS.pitch) + 1);
  const dots = new Float32Array(cols * rows * STRIDE);
  for (let i = 0; i < cols * rows; i++) {
    const speed = 1 - SPREAD + random() * SPREAD * 2;
    const phase = random() * WINDOW_MS;
    const fraction = (phase % (PULSE_MS * speed)) / (PULSE_MS * speed);
    dots.set([offset + (i % cols) * ATLAS.pitch, offset + Math.floor(i / cols) * ATLAS.pitch, speed, Math.round(phase), 0.5 - 0.5 * Math.cos(fraction * Math.PI * 2)], i * STRIDE);
  }
  return dots;
}

function rgb(color: string): [number, number, number] {
  const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  probe.fillStyle = color;
  probe.fillRect(0, 0, 1, 1);
  const [r = 0, g = 0, b = 0] = probe.getImageData(0, 0, 1, 1).data;
  return [r / 255, g / 255, b / 255];
}

function still(canvas: HTMLCanvasElement, dots: Float32Array, ratio: number): Painter {
  const context = canvas.getContext("2d");
  return {
    tint(color) {
      if (!context) return;
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
      context.clearRect(0, 0, canvas.width, canvas.height);
      context.fillStyle = color;
      for (let i = 0; i < dots.length; i += STRIDE) {
        const value = dots[i + 4]!;
        context.globalAlpha = ALPHA * value;
        context.beginPath();
        context.arc(dots[i]! + ATLAS.dot / 2, dots[i + 1]! + ATLAS.dot / 2, (ATLAS.dot / 2) * value, 0, Math.PI * 2);
        context.fill();
      }
    },
  };
}

const VERTEX = `
attribute vec2 a_pos;
attribute vec3 a_dot;
uniform vec2 u_res;
uniform float u_ratio;
uniform float u_scale;
uniform float u_time;
varying vec2 v_tile;
varying float v_level;
float ease(float t) {
  float u = t;
  for (int i = 0; i < 6; i++) {
    float v = 1.0 - u;
    float x = 1.26 * u * v * v + 1.74 * u * u * v + u * u * u - t;
    float d = 1.26 * v * v + 0.96 * u * v + 1.26 * u * u;
    u = clamp(u - x / d, 0.0, 1.0);
  }
  return u * u * (3.0 - 2.0 * u);
}
void main() {
  float level = a_dot.z;
  if (u_time >= 0.0) {
    float period = ${PULSE_MS.toFixed(1)} * a_dot.x;
    float p = mod(u_time + a_dot.y, period) / period;
    level = ease(1.0 - abs(2.0 * p - 1.0));
  }
  float index = floor(level * ${(ATLAS.steps - 1).toFixed(1)} + 0.5);
  v_tile = vec2(mod(index, ${ATLAS.cols.toFixed(1)}), floor(index / ${ATLAS.cols.toFixed(1)}));
  v_level = level;
  vec2 centre = (a_pos + ${(ATLAS.dot / 2).toFixed(2)}) * u_ratio;
  vec2 origin = floor(centre - ${(ATLAS.dotAt + ATLAS.dot / 2).toFixed(2)} * u_scale + 0.5);
  vec2 middle = origin + ${(ATLAS.pitch / 2).toFixed(1)} * u_scale;
  gl_Position = vec4(middle / u_res * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
  gl_PointSize = ${ATLAS.pitch.toFixed(1)} * u_scale;
}`;

const FRAGMENT = `
precision mediump float;
uniform sampler2D u_atlas;
uniform vec2 u_size;
uniform float u_tile;
uniform vec3 u_color;
varying vec2 v_tile;
varying float v_level;
void main() {
  vec2 texel = v_tile * u_tile + floor(gl_PointCoord * u_tile) + 0.5;
  float a = ${ALPHA.toFixed(2)} * v_level * texture2D(u_atlas, texel / u_size).r;
  gl_FragColor = vec4(u_color * a, a);
}`;

function program(gl: WebGLRenderingContext): WebGLProgram | undefined {
  const linked = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
    const shader = gl.createShader(type);
    if (!shader) return undefined;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(linked, shader);
  }
  gl.linkProgram(linked);
  return gl.getProgramParameter(linked, gl.LINK_STATUS) ? linked : undefined;
}

function webgl(canvas: HTMLCanvasElement, dots: Float32Array, ratio: number, sheet: HTMLImageElement, scale: number): Painter | undefined {
  const gl = canvas.getContext("webgl", { premultipliedAlpha: true, antialias: false });
  if (!gl) return undefined;
  const [, largest = 0] = gl.getParameter(gl.ALIASED_POINT_SIZE_RANGE) as Float32Array;
  const linked = largest >= ATLAS.pitch * scale ? program(gl) : undefined;
  if (!linked) return undefined;
  gl.useProgram(linked);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, dots, gl.STATIC_DRAW);
  const bytes = STRIDE * Float32Array.BYTES_PER_ELEMENT;
  for (const [name, size, offset] of [["a_pos", 2, 0], ["a_dot", 3, 2]] as const) {
    const location = gl.getAttribLocation(linked, name);
    gl.enableVertexAttribArray(location);
    gl.vertexAttribPointer(location, size, gl.FLOAT, false, bytes, offset * Float32Array.BYTES_PER_ELEMENT);
  }
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, sheet);
  for (const parameter of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, parameter, gl.NEAREST);
  for (const parameter of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, parameter, gl.CLAMP_TO_EDGE);
  const uniform = (name: string) => gl.getUniformLocation(linked, name);
  gl.uniform2f(uniform("u_res"), canvas.width, canvas.height);
  gl.uniform2f(uniform("u_size"), sheet.naturalWidth, sheet.naturalHeight);
  gl.uniform1f(uniform("u_ratio"), ratio);
  gl.uniform1f(uniform("u_scale"), scale);
  gl.uniform1f(uniform("u_tile"), ATLAS.pitch * scale);
  gl.uniform1i(uniform("u_atlas"), 0);
  gl.viewport(0, 0, canvas.width, canvas.height);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  let last = -1;
  const draw = (ms: number) => {
    last = ms;
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniform1f(uniform("u_time"), ms);
    gl.drawArrays(gl.POINTS, 0, dots.length / STRIDE);
  };
  return {
    draw,
    tint(color) {
      gl.uniform3f(uniform("u_color"), ...rgb(color));
      draw(last);
    },
    dispose: () => gl.getExtension("WEBGL_lose_context")?.loseContext(),
  };
}

export async function paint(canvas: HTMLCanvasElement, width: number, height: number, ratio: number, gl: boolean): Promise<Painter> {
  const dots = field(width, height);
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  canvas.style.width = `${width}px`;
  canvas.style.height = `${height}px`;
  if (!gl) return still(canvas, dots, ratio);
  const scale = Math.min(3, Math.max(1, Math.round(ratio))) as (typeof ATLAS.scales)[number];
  const sheet = new Image();
  const ready = await new Promise<boolean>((resolve) => {
    sheet.onload = () => resolve(true);
    sheet.onerror = () => resolve(false);
    sheet.src = SHEETS[scale];
  });
  return (ready && webgl(canvas, dots, ratio, sheet, scale)) || still(canvas, dots, ratio);
}
