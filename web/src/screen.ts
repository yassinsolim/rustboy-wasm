import { SCREEN } from "./core.ts";

const VERTEX = `#version 300 es
out vec2 uv;
void main() {
  vec2 corner = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2.0;
  uv = vec2(corner.x, 1.0 - corner.y);
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}`;

const FRAGMENT = `#version 300 es
precision highp float;
uniform sampler2D frame;
uniform vec2 cell;   // output pixels per LCD pixel
uniform vec3 paper;  // the lightest shade
uniform float grid;
in vec2 uv;
out vec4 color;
void main() {
  vec2 position = uv * vec2(${SCREEN.width}.0, ${SCREEN.height}.0);
  vec2 inside = fract(position);
  // Sharp pixels whose edges are blended over one output pixel, so sizes that
  // are not a multiple of 160x144 stay even.
  vec2 blend = clamp(inside * cell, 0.0, 0.5) + clamp((inside - 1.0) * cell + 0.5, 0.0, 0.5);
  vec3 ink = texture(frame, (floor(position) + blend) / vec2(textureSize(frame, 0))).rgb;
  // The gap between LCD cells lets the unlit panel show through.
  vec2 edge = min(inside, 1.0 - inside) * cell;
  float gap = 1.0 - smoothstep(0.35, 0.95, min(edge.x, edge.y));
  color = vec4(mix(ink, paper * 0.94, gap * grid), 1.0);
}`;

/** Draws frames on a canvas, through a shader when WebGL 2 is available. */
export class Screen {
  grid = false;
  readonly #canvas: HTMLCanvasElement;
  readonly #gl: WebGL2RenderingContext | null;
  readonly #flat: CanvasRenderingContext2D | null;
  #uniforms: Record<"cell" | "paper" | "grid", WebGLUniformLocation | null> | null = null;

  constructor(canvas: HTMLCanvasElement) {
    this.#canvas = canvas;
    // The drawing buffer is kept so that screenshots of a paused game work.
    this.#gl = canvas.getContext("webgl2", { alpha: false, antialias: false, preserveDrawingBuffer: true });
    this.#flat = this.#gl ? null : canvas.getContext("2d");
    if (this.#gl) {
      this.#setUp(this.#gl);
      canvas.addEventListener("webglcontextlost", (event) => {
        event.preventDefault();
        this.#uniforms = null;
      });
      canvas.addEventListener("webglcontextrestored", () => this.#setUp(this.#gl!));
    }
  }

  get hasShader(): boolean {
    return this.#gl !== null;
  }

  draw(pixels: Uint8Array<ArrayBuffer>, paper: number): void {
    if (this.#flat) {
      const data = new Uint8ClampedArray(pixels);
      this.#flat.putImageData(new ImageData(data, SCREEN.width, SCREEN.height), 0, 0);
      return;
    }
    const gl = this.#gl;
    if (!gl || !this.#uniforms) return;
    const ratio = window.devicePixelRatio;
    const width = Math.max(SCREEN.width, Math.round(this.#canvas.clientWidth * ratio));
    const height = Math.max(SCREEN.height, Math.round(this.#canvas.clientHeight * ratio));
    if (this.#canvas.width !== width || this.#canvas.height !== height) {
      this.#canvas.width = width;
      this.#canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, SCREEN.width, SCREEN.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    gl.uniform2f(this.#uniforms.cell, width / SCREEN.width, height / SCREEN.height);
    gl.uniform3f(this.#uniforms.paper, (paper >> 16) / 255, ((paper >> 8) & 255) / 255, (paper & 255) / 255);
    gl.uniform1f(this.#uniforms.grid, this.grid ? 0.42 : 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  #setUp(gl: WebGL2RenderingContext): void {
    const program = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
      const shader = gl.createShader(type)!;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      if (gl.isContextLost()) return;
      throw new Error(`LCD shader: ${gl.getProgramInfoLog(program)}`);
    }
    gl.useProgram(program);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, SCREEN.width, SCREEN.height);
    for (const parameter of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) {
      gl.texParameteri(gl.TEXTURE_2D, parameter, gl.CLAMP_TO_EDGE);
    }
    for (const parameter of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) {
      gl.texParameteri(gl.TEXTURE_2D, parameter, gl.LINEAR);
    }
    const uniform = (name: string) => gl.getUniformLocation(program, name);
    this.#uniforms = { cell: uniform("cell"), paper: uniform("paper"), grid: uniform("grid") };
  }
}
