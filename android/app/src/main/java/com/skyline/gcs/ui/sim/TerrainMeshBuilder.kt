package com.skyline.gcs.ui.sim

import com.google.android.filament.Engine
import com.google.android.filament.IndexBuffer
import com.google.android.filament.RenderableManager
import com.google.android.filament.VertexBuffer
import io.github.sceneview.node.Node
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Terrain mesh from a height grid with distance-based LOD: full resolution within `nearM` of
 * the centre, every 2nd vertex to `midM`, every 4th beyond. Heights come from the same DEM tiles
 * the mission planner uses (GcsCore.elevation) or a flat field for training.
 *
 * Built directly with Filament buffers (one draw call, 16-bit indices, no per-frame work).
 */
class TerrainMeshBuilder(private val engine: Engine) {

    fun buildFlatField(sizeM: Float, cells: Int): Node = build(sizeM, cells) { _, _ -> 0f }

    /** `height(eastM, northM)` in metres relative to home. */
    fun build(sizeM: Float, cells: Int, nearM: Float = 150f, midM: Float = 400f, height: (Float, Float) -> Float): Node {
        val n = cells + 1
        val step = sizeM / cells
        val half = sizeM / 2
        val positions = ByteBuffer.allocateDirect(n * n * 3 * 4).order(ByteOrder.nativeOrder())
        val colors = ByteBuffer.allocateDirect(n * n * 4).order(ByteOrder.nativeOrder())
        for (j in 0 until n) for (i in 0 until n) {
            val e = -half + i * step; val no = -half + j * step
            val h = height(e, no)
            positions.putFloat(e).putFloat(h).putFloat(-no)
            val g = (90 + (h * 2).toInt()).coerceIn(60, 160)
            colors.put(40.toByte()).put(g.toByte()).put(35.toByte()).put(255.toByte())
        }
        positions.flip(); colors.flip()

        // LOD: choose stride per quad by distance from centre (cracks hidden by skirt-free overlap
        // because coarse quads share edge vertices with the fine ring at multiples of 4).
        val idx = ArrayList<Short>(cells * cells * 6)
        var j = 0
        while (j < cells) {
            var i = 0
            val dj = kotlin.math.abs(-half + j * step)
            while (i < cells) {
                val di = kotlin.math.abs(-half + i * step)
                val d = maxOf(di, dj)
                val s = when { d < nearM -> 1; d < midM -> 2; else -> 4 }.coerceAtMost(minOf(cells - i, cells - j))
                val a = (j * n + i); val b = a + s; val c = a + s * n; val dd = c + s
                idx += a.toShort(); idx += c.toShort(); idx += b.toShort()
                idx += b.toShort(); idx += c.toShort(); idx += dd.toShort()
                i += s
            }
            j += if (dj < nearM) 1 else if (dj < midM) 2 else 4
        }
        val ib = ByteBuffer.allocateDirect(idx.size * 2).order(ByteOrder.nativeOrder())
        idx.forEach { ib.putShort(it) }; ib.flip()

        val vb = VertexBuffer.Builder().vertexCount(n * n).bufferCount(2)
            .attribute(VertexBuffer.VertexAttribute.POSITION, 0, VertexBuffer.AttributeType.FLOAT3, 0, 12)
            .attribute(VertexBuffer.VertexAttribute.COLOR, 1, VertexBuffer.AttributeType.UBYTE4, 0, 4)
            .normalized(VertexBuffer.VertexAttribute.COLOR)
            .build(engine)
        vb.setBufferAt(engine, 0, positions); vb.setBufferAt(engine, 1, colors)
        val indexBuffer = IndexBuffer.Builder().indexCount(idx.size).bufferType(IndexBuffer.Builder.IndexType.USHORT).build(engine)
        indexBuffer.setBuffer(engine, ib)

        val entity = com.google.android.filament.EntityManager.get().create()
        RenderableManager.Builder(1)
            .boundingBox(com.google.android.filament.Box(0f, 0f, 0f, half, 500f, half))
            .geometry(0, RenderableManager.PrimitiveType.TRIANGLES, vb, indexBuffer, 0, idx.size)
            .culling(false)
            .build(engine, entity)
        return Node(engine, entity)
    }
}
