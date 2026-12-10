package com.danted4.torrenter

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.torrenter.TitleParts

@Composable
fun ModeSwitch(
    magnet: Boolean,
    palette: Palette,
    onToggle: () -> Unit,
) {
    Row(
        modifier =
            Modifier
                .background(palette.row, RoundedCornerShape(2.dp))
                .border(1.dp, palette.dim, RoundedCornerShape(2.dp))
                .clickable(onClick = onToggle)
                .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            "MAGNET",
            color = if (magnet) palette.fg else palette.dim,
            fontFamily = FontFamily.Monospace,
            fontSize = 13.sp,
        )
        SwapArrows(palette.fg)
        Text(
            "HTTP",
            color = if (!magnet) palette.fg else palette.dim,
            fontFamily = FontFamily.Monospace,
            fontSize = 13.sp,
        )
    }
}

@Composable
fun SeedToggle(
    seed: Boolean,
    enabled: Boolean,
    palette: Palette,
    onChange: (Boolean) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.Bottom,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        SeedChoice(
            share = true,
            label = "seed ON",
            selected = seed && enabled,
            faded = !enabled,
            palette = palette,
            onClick = if (enabled) ({ onChange(true) }) else null,
        )
        SeedChoice(
            share = false,
            label = "seed OFF",
            selected = !seed && enabled,
            faded = !enabled,
            palette = palette,
            onClick = if (enabled) ({ onChange(false) }) else null,
        )
    }
}

@Composable
private fun SeedChoice(
    share: Boolean,
    label: String,
    selected: Boolean,
    faded: Boolean,
    palette: Palette,
    onClick: (() -> Unit)?,
) {
    val color =
        when {
            faded -> palette.dim.copy(alpha = 70f / 255f)
            selected -> palette.fg
            else -> palette.dim
        }
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = Modifier.then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier),
    ) {
        SeedGlyph(
            share = share,
            selected = selected,
            faded = faded,
            palette = palette,
            glyphSize = 13.dp,
        )
        Text(
            label,
            color = color,
            fontFamily = FontFamily.Monospace,
            fontSize = 8.sp,
            lineHeight = 9.sp,
        )
    }
}

@Composable
fun SeedGlyph(
    share: Boolean,
    selected: Boolean,
    faded: Boolean,
    palette: Palette,
    onClick: (() -> Unit)? = null,
    glyphSize: Dp = 16.dp,
) {
    val color =
        when {
            faded -> palette.dim.copy(alpha = 70f / 255f)
            selected -> palette.fg
            else -> palette.dim
        }
    val box =
        Modifier
            .padding(2.dp)
            .then(
                if (selected && !faded) {
                    Modifier.border(1.2.dp, color, RoundedCornerShape(2.dp))
                } else {
                    Modifier
                },
            ).padding(2.dp)
            .size(glyphSize)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
    Box(modifier = box, contentAlignment = Alignment.Center) {
        Canvas(Modifier.size(glyphSize)) {
            val stroke = Stroke(width = 1.2.dp.toPx(), cap = StrokeCap.Round)
            val c = Offset(this.size.width / 2f, this.size.height / 2f)
            val unit = this.size.width / 16f
            if (share) {
                drawCircle(color = color, radius = 4.4f * unit, center = Offset(c.x, c.y + 1.5f * unit), style = stroke)
                val halo = Path()
                for (i in 0..10) {
                    val x = -5f + i
                    val y = -5.4f + (x * x) / 16f
                    val p = Offset(c.x + x * 0.85f * unit, c.y + y * unit)
                    if (i == 0) halo.moveTo(p.x, p.y) else halo.lineTo(p.x, p.y)
                }
                drawPath(halo, color = color, style = stroke)
            } else {
                drawCircle(color = color, radius = 4.4f * unit, center = Offset(c.x, c.y + 1.8f * unit), style = stroke)
                drawLine(
                    color,
                    Offset(c.x - 2.4f * unit, c.y - 1.6f * unit),
                    Offset(c.x - 4.6f * unit, c.y - 6.4f * unit),
                    strokeWidth = stroke.width,
                    cap = StrokeCap.Round,
                )
                drawLine(
                    color,
                    Offset(c.x + 2.4f * unit, c.y - 1.6f * unit),
                    Offset(c.x + 4.6f * unit, c.y - 6.4f * unit),
                    strokeWidth = stroke.width,
                    cap = StrokeCap.Round,
                )
            }
        }
    }
}

@Composable
fun ThemeSwatches(
    selected: ThemeId,
    onSelect: (ThemeId) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        ThemeId.entries.forEach { id ->
            val fill = palette(id).fg
            val selectedHere = id == selected
            Box(
                modifier =
                    Modifier
                        .padding(2.dp)
                        .then(
                            if (selectedHere) {
                                Modifier.border(1.2.dp, fill, RoundedCornerShape(2.dp))
                            } else {
                                Modifier
                            },
                        ).padding(2.dp)
                        .size(16.dp)
                        .background(fill, RoundedCornerShape(2.dp))
                        .clickable { onSelect(id) },
            )
        }
    }
}

@Composable
private fun SwapArrows(color: Color) {
    Canvas(Modifier.size(22.dp, 16.dp)) {
        val stroke = Stroke(width = 1.6.dp.toPx(), cap = StrokeCap.Round)
        val c = Offset(size.width / 2f, size.height / 2f)
        // In dp, not pixels: raw pixel sizes drew the arrows a third of
        // their size (squashed) on a ~3x screen.
        val w = 7.dp.toPx()
        val head = 3.2.dp.toPx()
        val topY = c.y - 3.6.dp.toPx()
        val botY = c.y + 3.6.dp.toPx()
        val left = c.x - w
        val right = c.x + w
        drawLine(color, Offset(left, topY), Offset(right, topY), stroke.width, StrokeCap.Round)
        drawLine(color, Offset(right - head, topY - head), Offset(right, topY), stroke.width, StrokeCap.Round)
        drawLine(color, Offset(right - head, topY + head), Offset(right, topY), stroke.width, StrokeCap.Round)
        drawLine(color, Offset(right, botY), Offset(left, botY), stroke.width, StrokeCap.Round)
        drawLine(color, Offset(left + head, botY - head), Offset(left, botY), stroke.width, StrokeCap.Round)
        drawLine(color, Offset(left + head, botY + head), Offset(left, botY), stroke.width, StrokeCap.Round)
    }
}

/**
 * The first line of every inner page (settings, a job's files): "← name",
 * an optional detail and a note on the right, then a hairline. The arrow and
 * the name go back (the header never changes).
 */
@Composable
fun PageBar(
    name: String,
    palette: Palette,
    onBack: () -> Unit,
    detail: String? = null,
    note: String? = null,
    /** GitHub and Discord at the far right (the settings page). */
    links: Boolean = false,
    /** A link could not be opened (no browser): its name. */
    onLinkFailed: (String) -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // As tall as the MAGNET ⇄ HTTP row it replaces, so the bar sits at the
        // same height and the links do not move between screens.
        Row(
            modifier = Modifier.heightIn(min = PAGE_ROW),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.clickable(onClick = onBack).padding(end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                CogGlyph(color = palette.fg, open = true, onClick = onBack)
                Text(name, color = palette.dim, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
            }
            Text(
                detail ?: "",
                color = palette.fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            note?.let { Text(it, color = palette.dim, fontFamily = FontFamily.Monospace, fontSize = 12.sp) }
            if (links) BrandLinkPair(palette, onLinkFailed)
        }
        androidx.compose.material3.HorizontalDivider(color = mix(palette.rowAlt, palette.dim, 0.35f))
    }
}

/** The row under the header on every screen: the links' 48 dp touch height. */
val PAGE_ROW = 48.dp

/**
 * GitHub and Discord side by side: the right end of the main screen's
 * MAGNET ⇄ HTTP row and of the settings page bar, at the same height.
 */
@Composable
fun BrandLinkPair(
    palette: Palette,
    onFailed: (String) -> Unit,
) {
    // About 12 dp between the marks: their touch boxes are full height but
    // only as wide as the outline, so the pair stays tight.
    Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        BrandLink(Links.GITHUB_MARK, "GitHub", Links.GITHUB, palette, onFailed)
        BrandLink(Links.DISCORD_MARK, "Discord", Links.DISCORD, palette, onFailed)
    }
}

/** The header cog (opens settings); `open` draws the page bar's back arrow instead. */
@Composable
fun CogGlyph(
    color: Color,
    open: Boolean = false,
    onClick: () -> Unit,
) {
    Canvas(
        Modifier
            .size(28.dp)
            .clickable(onClick = onClick),
    ) {
        val c = Offset(size.width / 2f, size.height / 2f)
        val unit = size.minDimension / 28f
        val stroke = 1.6f * unit * 1.4f
        if (open) {
            val arm = 8f * unit
            drawLine(color, Offset(c.x + arm, c.y), Offset(c.x - arm, c.y), stroke, StrokeCap.Round)
            drawLine(color, Offset(c.x - arm, c.y), Offset(c.x - arm + 6f * unit, c.y - 6f * unit), stroke, StrokeCap.Round)
            drawLine(color, Offset(c.x - arm, c.y), Offset(c.x - arm + 6f * unit, c.y + 6f * unit), stroke, StrokeCap.Round)
            return@Canvas
        }
        drawCircle(color, radius = 4.8f * unit * 1.2f, center = c, style = Stroke(width = stroke))
        drawCircle(color, radius = 1.6f * unit * 1.2f, center = c)
        for (step in 0 until 6) {
            val rad = Math.toRadians(step * 60.0)
            val dx = kotlin.math.cos(rad).toFloat()
            val dy = kotlin.math.sin(rad).toFloat()
            drawLine(
                color,
                Offset(c.x + dx * 6.4f * unit * 1.2f, c.y + dy * 6.4f * unit * 1.2f),
                Offset(c.x + dx * 8.8f * unit * 1.2f, c.y + dy * 8.8f * unit * 1.2f),
                stroke,
                StrokeCap.Round,
            )
        }
    }
}

/** Small selectable text chip (settings choices). */
@Composable
fun Chip(
    text: String,
    on: Boolean,
    palette: Palette,
    onClick: () -> Unit,
) {
    Text(
        text,
        color = if (on) palette.fg else palette.dim,
        fontFamily = FontFamily.Monospace,
        fontSize = 13.sp,
        modifier =
            Modifier
                .then(if (on) Modifier.border(1.dp, palette.fg, RoundedCornerShape(4.dp)) else Modifier)
                .clickable(onClick = onClick)
                .padding(horizontal = 10.dp, vertical = 5.dp),
    )
}

/** Next to the magnet box: open a .torrent file (a page with a folded corner). */
@Composable
fun UploadGlyph(
    color: Color,
    onClick: () -> Unit,
) {
    Canvas(
        Modifier
            .size(36.dp)
            .clickable(onClick = onClick)
            .padding(9.dp),
    ) {
        val u = size.minDimension / 16f
        val stroke = 1.2f * u * 1.4f
        val page =
            Path().apply {
                moveTo(3f * u, 1.5f * u)
                lineTo(10f * u, 1.5f * u)
                lineTo(13f * u, 4.5f * u)
                lineTo(13f * u, 14.5f * u)
                lineTo(3f * u, 14.5f * u)
                close()
            }
        drawPath(page, color, style = Stroke(width = stroke, cap = StrokeCap.Round))
        drawLine(color, Offset(10f * u, 1.5f * u), Offset(10f * u, 4.5f * u), stroke, StrokeCap.Round)
        drawLine(color, Offset(10f * u, 4.5f * u), Offset(13f * u, 4.5f * u), stroke, StrokeCap.Round)
    }
}

/** Where to report a problem and where to talk; the same on desktop and iOS. */
object Links {
    const val GITHUB = "https://github.com/danted4/torrenter/issues"

    /** The danted4 server's permanent invite to #welcome (no expiry). */
    const val DISCORD = "https://discord.gg/m2DGuDDx3b"

    // Simple Icons paths (CC0), 24-unit view box, with every number and arc
    // flag spelled out: Android's PathParser misreads packed arc flags
    // ("0 00-.07") and iOS clipped them. Same text as the iOS SVGs.

    /** Simple Icons `github` (CC0), 24-unit view box. */
    const val GITHUB_MARK = "M 12 0.297 c -6.63 0 -12 5.373 -12 12 c 0 5.303 3.438 9.8 8.205 11.385 c 0.6 0.113 0.82 -0.258 0.82 -0.577 c 0 -0.285 -0.01 -1.04 -0.015 -2.04 c -3.338 0.724 -4.042 -1.61 -4.042 -1.61 C 4.422 18.07 3.633 17.7 3.633 17.7 c -1.087 -0.744 0.084 -0.729 0.084 -0.729 c 1.205 0.084 1.838 1.236 1.838 1.236 c 1.07 1.835 2.809 1.305 3.495 0.998 c 0.108 -0.776 0.417 -1.305 0.76 -1.605 c -2.665 -0.3 -5.466 -1.332 -5.466 -5.93 c 0 -1.31 0.465 -2.38 1.235 -3.22 c -0.135 -0.303 -0.54 -1.523 0.105 -3.176 c 0 0 1.005 -0.322 3.3 1.23 c 0.96 -0.267 1.98 -0.399 3 -0.405 c 1.02 0.006 2.04 0.138 3 0.405 c 2.28 -1.552 3.285 -1.23 3.285 -1.23 c 0.645 1.653 0.24 2.873 0.12 3.176 c 0.765 0.84 1.23 1.91 1.23 3.22 c 0 4.61 -2.805 5.625 -5.475 5.92 c 0.42 0.36 0.81 1.096 0.81 2.22 c 0 1.606 -0.015 2.896 -0.015 3.286 c 0 0.315 0.21 0.69 0.825 0.57 C 20.565 22.092 24 17.592 24 12.297 c 0 -6.627 -5.373 -12 -12 -12"

    /** Simple Icons `discord` (CC0), 24-unit view box. */
    const val DISCORD_MARK = "M 20.317 4.3698 a 19.7913 19.7913 0 0 0 -4.8851 -1.5152 a 0.0741 0.0741 0 0 0 -0.0785 0.0371 c -0.211 0.3753 -0.4447 0.8648 -0.6083 1.2495 c -1.8447 -0.2762 -3.68 -0.2762 -5.4868 0 c -0.1636 -0.3933 -0.4058 -0.8742 -0.6177 -1.2495 a 0.077 0.077 0 0 0 -0.0785 -0.037 a 19.7363 19.7363 0 0 0 -4.8852 1.515 a 0.0699 0.0699 0 0 0 -0.0321 0.0277 C 0.5334 9.0458 -0.319 13.5799 0.0992 18.0578 a 0.0824 0.0824 0 0 0 0.0312 0.0561 c 2.0528 1.5076 4.0413 2.4228 5.9929 3.0294 a 0.0777 0.0777 0 0 0 0.0842 -0.0276 c 0.4616 -0.6304 0.8731 -1.2952 1.226 -1.9942 a 0.076 0.076 0 0 0 -0.0416 -0.1057 c -0.6528 -0.2476 -1.2743 -0.5495 -1.8722 -0.8923 a 0.077 0.077 0 0 1 -0.0076 -0.1277 c 0.1258 -0.0943 0.2517 -0.1923 0.3718 -0.2914 a 0.0743 0.0743 0 0 1 0.0776 -0.0105 c 3.9278 1.7933 8.18 1.7933 12.0614 0 a 0.0739 0.0739 0 0 1 0.0785 0.0095 c 0.1202 0.099 0.246 0.1981 0.3728 0.2924 a 0.077 0.077 0 0 1 -0.0066 0.1276 a 12.2986 12.2986 0 0 1 -1.873 0.8914 a 0.0766 0.0766 0 0 0 -0.0407 0.1067 c 0.3604 0.698 0.7719 1.3628 1.225 1.9932 a 0.076 0.076 0 0 0 0.0842 0.0286 c 1.961 -0.6067 3.9495 -1.5219 6.0023 -3.0294 a 0.077 0.077 0 0 0 0.0313 -0.0552 c 0.5004 -5.177 -0.8382 -9.6739 -3.5485 -13.6604 a 0.061 0.061 0 0 0 -0.0312 -0.0286 z M 8.02 15.3312 c -1.1825 0 -2.1569 -1.0857 -2.1569 -2.419 c 0 -1.3332 0.9555 -2.4189 2.157 -2.4189 c 1.2108 0 2.1757 1.0952 2.1568 2.419 c 0 1.3332 -0.9555 2.4189 -2.1569 2.4189 z m 7.9748 0 c -1.1825 0 -2.1569 -1.0857 -2.1569 -2.419 c 0 -1.3332 0.9554 -2.4189 2.1569 -2.4189 c 1.2108 0 2.1757 1.0952 2.1568 2.419 c 0 1.3332 -0.946 2.4189 -2.1568 2.4189 Z"
}

/**
 * A mark that opens [url]: dim, lit with an outline while pressed. The mark
 * alone keeps the row lean; [name] is what TalkBack reads. The touch area is
 * at least 48 dp even though the outline is small.
 */
@Composable
fun BrandLink(
    mark: String,
    name: String,
    url: String,
    palette: Palette,
    onFailed: (String) -> Unit,
) {
    val uri = LocalUriHandler.current
    val path = remember(mark) { PathParser().parsePathString(mark).toPath() }
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val color = if (pressed) palette.fg else palette.dim
    val shape = RoundedCornerShape(4.dp)
    Box(
        modifier =
            Modifier
                // Full touch height; the width stays the outline's so the
                // marks sit close (Compose still widens the touch area where
                // nothing else is hit).
                .heightIn(min = PAGE_ROW)
                .semantics { contentDescription = name }
                .clickable(
                    interactionSource = source,
                    indication = null,
                    onClickLabel = "open $name in the browser",
                    role = Role.Button,
                ) {
                    if (runCatching { uri.openUri(url) }.isFailure) onFailed(name)
                },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(
            modifier =
                Modifier
                    .border(1.dp, if (pressed) palette.fg else Color.Transparent, shape)
                    .padding(5.dp)
                    .size(18.dp),
        ) {
            scale(size.width / 24f, pivot = Offset.Zero) { drawPath(path, color) }
        }
    }
}

/**
 * The header title, the same as the desktop's: the brand mark and
 * "torrenter" (back to the main screen), then "v1.2.3 · by danted4" small and
 * dim. The version opens its GitHub release and the owner their profile; both
 * light up with an outline while pressed. The small line sits beside the
 * wordmark, centred on it, and drops under it when the row is too narrow.
 */
@Composable
fun TitleLockup(
    parts: TitleParts,
    palette: Palette,
    onHome: () -> Unit,
    onLinkFailed: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Layout(
        modifier = modifier,
        content = {
            Row(
                modifier = Modifier.clickable(onClickLabel = "main screen", role = Role.Button, onClick = onHome),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(MARK_GAP),
            ) {
                Image(
                    painter = painterResource(R.drawable.ic_brand),
                    contentDescription = null,
                    modifier = Modifier.size(MARK_SIZE),
                )
                // 20 sp (the desktop's is 24) so the whole title fits on one
                // line from 360 dp up; larger font scales stack it.
                Text(parts.name, color = palette.fg, fontFamily = FontFamily.Monospace, fontSize = 20.sp)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                TitleLink(parts.version, "the release page", parts.releaseUrl, palette, onLinkFailed)
                Text(" · by ", color = palette.dim, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 1, softWrap = false)
                TitleLink(parts.owner, "the profile", parts.ownerUrl, palette, onLinkFailed)
            }
        },
    ) { measurables, constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val word = measurables[0].measure(loose)
        val gap = 8.dp.roundToPx()
        val indent = (MARK_SIZE + MARK_GAP).roundToPx()
        // Decide from the line's natural width, then measure it once with the
        // room it really has (beside the wordmark, or after the indent).
        val natural = measurables[1].maxIntrinsicWidth(Constraints.Infinity)
        val oneLine = word.width + gap + natural <= constraints.maxWidth
        val room = constraints.maxWidth - if (oneLine) word.width + gap else indent
        val line = measurables[1].measure(loose.copy(maxWidth = room.coerceAtLeast(0)))
        if (oneLine) {
            val height = maxOf(word.height, line.height)
            layout(constraints.constrainWidth(word.width + gap + line.width), constraints.constrainHeight(height)) {
                word.place(0, (height - word.height) / 2)
                line.place(word.width + gap, (height - line.height) / 2)
            }
        } else {
            // Under the wordmark's text, not under the mark.
            val width = maxOf(word.width, indent + line.width)
            layout(constraints.constrainWidth(width), constraints.constrainHeight(word.height + line.height)) {
                word.place(0, 0)
                line.place(indent, word.height)
            }
        }
    }
}

private val MARK_SIZE = 28.dp
private val MARK_GAP = 10.dp

/**
 * One link in the title's small line. The text stays small; Compose widens a
 * small clickable's touch area towards 48 dp without layout space, except
 * where a neighbour is hit directly: above it that is the wordmark (home),
 * so the extra reach is mostly below and to the sides.
 */
@Composable
private fun TitleLink(
    text: String,
    name: String,
    url: String,
    palette: Palette,
    onFailed: (String) -> Unit,
) {
    val uri = LocalUriHandler.current
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    Text(
        text,
        color = if (pressed) palette.fg else palette.dim,
        fontFamily = FontFamily.Monospace,
        fontSize = 11.sp,
        maxLines = 1,
        softWrap = false,
        modifier =
            Modifier
                .border(1.dp, if (pressed) palette.fg else Color.Transparent, RoundedCornerShape(3.dp))
                .clickable(
                    interactionSource = source,
                    indication = null,
                    onClickLabel = "open $name in the browser",
                    role = Role.Button,
                ) {
                    if (runCatching { uri.openUri(url) }.isFailure) onFailed(name)
                }
                .padding(horizontal = 2.dp, vertical = 1.dp),
    )
}
