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
        val w = 7f
        val head = 3.2f
        val topY = c.y - 3.6f
        val botY = c.y + 3.6f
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

/** Header cog: opens settings; a back arrow while settings are open. */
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

    /** Simple Icons `github` (CC0), 24-unit view box. */
    const val GITHUB_MARK = "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"

    /** Simple Icons `discord` (CC0), 24-unit view box. */
    const val DISCORD_MARK = "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"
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
