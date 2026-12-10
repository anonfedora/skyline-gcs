package com.skyline.gcs.compliance

import android.content.Context
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Entity
import androidx.room.Insert
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.Update
import kotlinx.coroutines.flow.Flow

/** One flight, as NCAA and clients ask for it. Stored only on the device. */
@Entity(tableName = "flights")
data class FlightRecord(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    val startedAt: Long,
    val endedAt: Long,
    val pilot: String,
    val drone: String,
    val droneSerial: String,
    val permitId: Long?,
    val areaName: String,
    val lat: Double,
    val lon: Double,
    val maxAltM: Float,
    val maxDistM: Float,
    val purpose: String,
    val tlogPath: String?,
    val simulated: Boolean,
    val exported: Boolean = false,
)

/** NCAA operating permit / ONSA clearance details, stored locally. */
@Entity(tableName = "permits")
data class Permit(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    val reference: String,
    val issuer: String,        // "NCAA" or "ONSA"
    val holder: String,
    val validFrom: Long,
    val validTo: Long,
    val areaDescription: String,
    val conditions: String,
)

@Dao
interface FlightDao {
    @Insert suspend fun insert(f: FlightRecord): Long
    @Update suspend fun update(f: FlightRecord)
    @Query("SELECT * FROM flights ORDER BY startedAt DESC") fun all(): Flow<List<FlightRecord>>
    @Query("SELECT * FROM flights WHERE startedAt BETWEEN :from AND :to ORDER BY startedAt") suspend fun range(from: Long, to: Long): List<FlightRecord>
    @Query("SELECT * FROM flights WHERE endedAt < :before") suspend fun olderThan(before: Long): List<FlightRecord>
    @Query("DELETE FROM flights WHERE id IN (:ids)") suspend fun delete(ids: List<Long>)
}

@Dao
interface PermitDao {
    @Insert suspend fun insert(p: Permit): Long
    @Query("SELECT * FROM permits ORDER BY validTo DESC") fun all(): Flow<List<Permit>>
    @Query("SELECT * FROM permits WHERE validFrom <= :now AND validTo >= :now ORDER BY validTo DESC LIMIT 1") suspend fun active(now: Long): Permit?
}

@Database(entities = [FlightRecord::class, Permit::class], version = 1, exportSchema = true)
abstract class ComplianceDb : RoomDatabase() {
    abstract fun flights(): FlightDao
    abstract fun permits(): PermitDao

    companion object {
        @Volatile private var db: ComplianceDb? = null
        fun get(ctx: Context): ComplianceDb = db ?: synchronized(this) {
            db ?: Room.databaseBuilder(ctx.applicationContext, ComplianceDb::class.java, "compliance.db").build().also { db = it }
        }
    }
}

/** Synchronous view used by the arming checklist (refreshed whenever permits change). */
object PermitStore {
    @Volatile private var active: Permit? = null
    fun hasActivePermit(): Boolean = active?.let { System.currentTimeMillis() in it.validFrom..it.validTo } ?: false
    suspend fun refresh(ctx: Context) { active = ComplianceDb.get(ctx).permits().active(System.currentTimeMillis()) }
}
