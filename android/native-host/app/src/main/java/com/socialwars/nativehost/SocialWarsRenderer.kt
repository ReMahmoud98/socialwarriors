package com.socialwars.nativehost

import android.opengl.GLES20
import android.opengl.GLSurfaceView
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.max
import kotlin.math.min

internal class SocialWarsRenderer : GLSurfaceView.Renderer {
    private val vertexShader = """
        attribute vec2 aPosition;
        attribute vec4 aColor;
        varying vec4 vColor;
        void main() { gl_Position = vec4(aPosition, 0.0, 1.0); vColor = aColor; }
    """.trimIndent()
    private val fragmentShader = """
        precision mediump float;
        varying vec4 vColor;
        void main() { gl_FragColor = vColor; }
    """.trimIndent()

    private var program = 0
    private var positionHandle = 0
    private var colorHandle = 0
    private var width = 1
    private var height = 1
    private var centerX = 6f
    private var centerY = 5f
    private var zoom = 1f
    private val tileWidth = 64f
    private val tileHeight = 32f

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        GLES20.glClearColor(0.035f, 0.075f, 0.11f, 1f)
        program = GLES20.glCreateProgram().also {
            val vertex = compile(GLES20.GL_VERTEX_SHADER, vertexShader)
            val fragment = compile(GLES20.GL_FRAGMENT_SHADER, fragmentShader)
            GLES20.glAttachShader(it, vertex)
            GLES20.glAttachShader(it, fragment)
            GLES20.glLinkProgram(it)
            val status = IntArray(1)
            GLES20.glGetProgramiv(it, GLES20.GL_LINK_STATUS, status, 0)
            check(status[0] == GLES20.GL_TRUE) { GLES20.glGetProgramInfoLog(it) }
            GLES20.glDeleteShader(vertex)
            GLES20.glDeleteShader(fragment)
        }
        positionHandle = GLES20.glGetAttribLocation(program, "aPosition")
        colorHandle = GLES20.glGetAttribLocation(program, "aColor")
    }

    override fun onSurfaceChanged(gl: GL10?, w: Int, h: Int) {
        width = max(1, w)
        height = max(1, h)
        GLES20.glViewport(0, 0, width, height)
    }

    override fun onDrawFrame(gl: GL10?) {
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        if (program == 0) return
        val vertices = ArrayList<Float>(12 * 10 * 6 * 6)
        val worldX = FloatArray(13 * 11)
        val worldY = FloatArray(13 * 11)
        var pointIndex = 0
        for (x in 0..12) for (y in 0..10) {
            worldX[pointIndex] = x.toFloat()
            worldY[pointIndex] = y.toFloat()
            pointIndex++
        }
        val projected = NativeBridge.projectGrid(
            centerX, centerY, zoom, width, height, tileWidth, tileHeight, worldX, worldY
        ) ?: return
        fun gridPoint(x: Int, y: Int): FloatArray {
            val index = (x * 11 + y) * 2
            return floatArrayOf(projected[index] / width * 2f - 1f, 1f - projected[index + 1] / height * 2f)
        }
        for (y in 0 until 10) for (x in 0 until 12) {
            val shade = if ((x + y) % 2 == 0) 0.19f else 0.22f
            val color = floatArrayOf(shade, shade + 0.10f, shade + 0.08f, 1f)
            val p0 = gridPoint(x, y)
            val p1 = gridPoint(x + 1, y)
            val p2 = gridPoint(x + 1, y + 1)
            val p3 = gridPoint(x, y + 1)
            quad(vertices, p0, p1, p2, p3, color)
            val edge = floatArrayOf(0.34f, 0.49f, 0.48f, 1f)
            line(vertices, p0, p1, edge); line(vertices, p1, p2, edge)
            line(vertices, p2, p3, edge); line(vertices, p3, p0, edge)
        }

        // Temporary native-preview markers; real extracted sprites replace these in the asset pass.
        marker(vertices, 3f, 3f, 0.48f, 0.67f, 0.72f)
        marker(vertices, 8f, 5f, 0.78f, 0.48f, 0.24f)

        val packed = vertices.toFloatArray()
        val positionData = FloatArray(packed.size / 6 * 2)
        val colorData = FloatArray(packed.size / 6 * 4)
        var pi = 0
        var ci = 0
        var i = 0
        while (i < packed.size) {
            positionData[pi++] = packed[i++]
            positionData[pi++] = packed[i++]
            colorData[ci++] = packed[i++]
            colorData[ci++] = packed[i++]
            colorData[ci++] = packed[i++]
            colorData[ci++] = packed[i++]
        }
        val positions = floatBuffer(positionData)
        val colors = floatBuffer(colorData)
        GLES20.glUseProgram(program)
        GLES20.glEnableVertexAttribArray(positionHandle)
        GLES20.glEnableVertexAttribArray(colorHandle)
        GLES20.glVertexAttribPointer(positionHandle, 2, GLES20.GL_FLOAT, false, 0, positions)
        GLES20.glVertexAttribPointer(colorHandle, 4, GLES20.GL_FLOAT, false, 0, colors)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, positionData.size / 2)
        GLES20.glDisableVertexAttribArray(positionHandle)
        GLES20.glDisableVertexAttribArray(colorHandle)
    }

    fun panBy(dx: Float, dy: Float) {
        centerX -= (dx / tileWidth + dy / tileHeight) / (2f * zoom)
        centerY -= (dy / tileHeight - dx / tileWidth) / (2f * zoom)
    }

    fun zoomBy(factor: Float) { zoom = min(2.5f, max(0.55f, zoom * factor)) }

    private fun project(x: Float, y: Float): FloatArray? {
        val point = NativeBridge.project(
            centerX, centerY, zoom, width, height, tileWidth, tileHeight, x, y
        ) ?: return null
        return floatArrayOf(point[0] / width * 2f - 1f, 1f - point[1] / height * 2f)
    }

    private fun marker(out: MutableList<Float>, x: Float, y: Float, r: Float, g: Float, b: Float) {
        val base = project(x, y) ?: return
        val top = project(x, y - 0.65f) ?: return
        val right = project(x + 0.35f, y - 0.3f) ?: return
        val left = project(x - 0.35f, y - 0.3f) ?: return
        val c = floatArrayOf(r, g, b, 1f)
        triangle(out, base, right, top, c)
        triangle(out, top, left, base, c)
    }

    private fun quad(out: MutableList<Float>, a: FloatArray, b: FloatArray, c: FloatArray, d: FloatArray, color: FloatArray) {
        triangle(out, a, b, c, color); triangle(out, a, c, d, color)
    }
    private fun line(out: MutableList<Float>, a: FloatArray, b: FloatArray, color: FloatArray) {
        val dx = b[0] - a[0]
        val dy = b[1] - a[1]
        val length = kotlin.math.sqrt(dx * dx + dy * dy).coerceAtLeast(0.00001f)
        val ox = -dy / length * 0.0015f
        val oy = dx / length * 0.0015f
        val p0 = floatArrayOf(a[0] + ox, a[1] + oy)
        val p1 = floatArrayOf(a[0] - ox, a[1] - oy)
        val p2 = floatArrayOf(b[0] - ox, b[1] - oy)
        val p3 = floatArrayOf(b[0] + ox, b[1] + oy)
        quad(out, p0, p1, p2, p3, color)
    }
    private fun triangle(out: MutableList<Float>, a: FloatArray, b: FloatArray, c: FloatArray, color: FloatArray) {
        for (p in arrayOf(a, b, c)) {
            out.add(p[0]); out.add(p[1])
            out.add(color[0]); out.add(color[1]); out.add(color[2]); out.add(color[3])
        }
    }
    private fun compile(type: Int, source: String): Int {
        val shader = GLES20.glCreateShader(type)
        GLES20.glShaderSource(shader, source)
        GLES20.glCompileShader(shader)
        val status = IntArray(1)
        GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, status, 0)
        check(status[0] == GLES20.GL_TRUE) { GLES20.glGetShaderInfoLog(shader) }
        return shader
    }
    private fun floatBuffer(data: FloatArray): FloatBuffer =
        ByteBuffer.allocateDirect(data.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer().apply { put(data); position(0) }
}
