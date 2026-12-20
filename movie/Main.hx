// Collectibles / Item ESP 3D Hover Text Overlay (AS3, embedded DejaVu Sans Bold).
//
// 100% D3D12-safe & AS3-verifier-safe Scaleform design matching VIper's verified Menu.hx /
// mod-enemy-marker / mod-manual-transmission primitives:
//   - ONLY axis-aligned filled drawRect quads (ZERO drawRoundRect, ZERO lineStyle / hairlines)
//   - ZERO graphics.clear() or mesh re-tessellation after construction
//   - Pre-allocated pool of 40 label Sprites created once in new()
//   - Never reads TextField.defaultTextFormat; updates color via .textColor only
//   - Short methods with NO break/continue and few locals (AS3 verifier error 1014 safe)
//
// Build: ./build.sh (needs Haxe 4 + python3); outputs esp_labels.gfx.

import flash.display.Shape;
import flash.display.Sprite;
import flash.text.Font;
import flash.text.TextField;
import flash.text.TextFormat;
import flash.text.TextFormatAlign;

@:font("../../../../crates/viper/menu/DejaVuSans-Bold.ttf", " -~")
class EspFont extends Font {}

class LabelSlot {
	static var TEXT_COLORS:Array<Int> = [
		0xFF6B6B, // 0: Red    (Weapons & Ammo)
		0xFFE066, // 1: Yellow (Collectibles)
		0x5CF27E, // 2: Green  (Consumables & Drugs)
		0x6BB8FF, // 3: Blue   (Magazines & Books)
		0xFF7AD9, // 4: Pink   (Cash & Jewelry)
		0xF2F5FA  // 5: White  (Junk / Unidentified)
	];

	static var ACCENT_COLORS:Array<Int> = [
		0xFF3333, // 0: Red
		0xFFD01C, // 1: Yellow
		0x2EE658, // 2: Green
		0x389BFF, // 3: Blue
		0xF542C8, // 4: Pink
		0xDCE4F0  // 5: White
	];

	public var root:Sprite;
	var bg:Shape;
	var accents:Array<Shape>;
	var pips:Array<Shape>;
	var shadow:TextField;
	var label:TextField;
	var activeColor:Int = -1;
	var lastText:String = "";
	var lastPillScale:Float = -1.0;
	var shown:Bool = false;

	public function new(fontName:String) {
		root = new Sprite();
		root.visible = false;

		bg = makeBackdrop();
		root.addChild(bg);

		accents = [];
		pips = [];
		for (c in ACCENT_COLORS) {
			var a = makeAccent(c);
			a.visible = false;
			root.addChild(a);
			accents.push(a);

			var p = makePip(c);
			p.visible = false;
			root.addChild(p);
			pips.push(p);
		}

		shadow = makeField(fontName, 0x000000);
		shadow.x = -159.0;
		shadow.y = -23.0;
		shadow.alpha = 0.88;
		root.addChild(shadow);

		label = makeField(fontName, 0xF2F5FA);
		label.x = -160.0;
		label.y = -24.0;
		root.addChild(label);
	}

	static function fillRect(s:Shape, x:Float, y:Float, w:Float, h:Float, color:Int, alpha:Float) {
		s.graphics.beginFill(color, alpha);
		s.graphics.drawRect(x, y, w, h);
		s.graphics.endFill();
	}

	static function makeBackdrop():Shape {
		var s = new Shape();
		fillRect(s, -50.0, -25.0, 100.0, 20.0, 0x090C12, 0.78);
		fillRect(s, -50.0, -25.0, 100.0, 1.0, 0xFFFFFF, 0.14);
		return s;
	}

	static function makeAccent(color:Int):Shape {
		var s = new Shape();
		fillRect(s, -50.0, -5.0, 100.0, 2.0, color, 0.95);
		return s;
	}

	static function makePip(color:Int):Shape {
		var s = new Shape();
		fillRect(s, -3.0, -3.0, 6.0, 6.0, 0x090C12, 0.92);
		fillRect(s, -2.0, -2.0, 4.0, 4.0, color, 0.98);
		return s;
	}

	static function makeField(fontName:String, color:Int):TextField {
		var t = new TextField();
		t.embedFonts = true;
		t.selectable = false;
		t.defaultTextFormat = new TextFormat(fontName, 13, color, null, null, null, null, null, TextFormatAlign.CENTER);
		t.width = 320.0;
		t.height = 22.0;
		return t;
	}

	function setColor(c:Int) {
		var idx = c;
		if (idx < 0 || idx >= TEXT_COLORS.length) idx = 5;
		if (activeColor != idx) {
			if (activeColor >= 0 && activeColor < accents.length) {
				accents[activeColor].visible = false;
				pips[activeColor].visible = false;
			}
			accents[idx].visible = true;
			pips[idx].visible = true;
			label.textColor = TEXT_COLORS[idx];
			activeColor = idx;
		}
	}

	function setLabel(text:String) {
		if (lastText != text) {
			lastText = text;
			shadow.text = text;
			label.text = text;
			var estW = text.length * 8.2 + 16.0;
			if (estW < 46.0) estW = 46.0;
			if (estW > 304.0) estW = 304.0;
			var ps = estW * 0.01;
			if (lastPillScale != ps) {
				lastPillScale = ps;
				bg.scaleX = ps;
				for (a in accents) {
					a.scaleX = ps;
				}
			}
		}
	}

	public function show(colorIdx:Int, sx:Float, sy:Float, sc:Float, text:String) {
		setColor(colorIdx);
		setLabel(text);
		root.x = sx;
		root.y = sy;
		root.scaleX = sc;
		root.scaleY = sc;
		if (!shown) {
			root.visible = true;
			shown = true;
		}
	}

	public function hide() {
		if (shown) {
			root.visible = false;
			shown = false;
		}
	}
}

class EspOverlay extends Sprite {
	static inline var MAX_LABELS = 40;

	var container:Sprite;
	var pool:Array<LabelSlot>;
	var activeCount:Int = 0;

	public function new() {
		super();
		Font.registerFont(EspFont);
		var fontName = new EspFont().fontName;

		container = new Sprite();
		container.visible = false;
		addChild(container);

		pool = [];
		for (_ in 0...MAX_LABELS) {
			var slot = new LabelSlot(fontName);
			pool.push(slot);
			container.addChild(slot.root);
		}
	}

	function applyEntry(used:Int, entry:String):Int {
		if (entry.length == 0) return used;
		var parts = entry.split("\t");
		if (parts.length < 5) return used;
		var col = Std.parseInt(parts[0]);
		var sx = Std.parseFloat(parts[1]);
		var sy = Std.parseFloat(parts[2]);
		var scPct = Std.parseFloat(parts[3]);
		var txt = parts[4];
		if (col == null || !Math.isFinite(sx) || !Math.isFinite(sy) || !Math.isFinite(scPct) || txt.length == 0) {
			return used;
		}
		if (scPct < 40.0) scPct = 40.0;
		if (scPct > 280.0) scPct = 280.0;
		pool[used].show(col, sx, sy, scPct * 0.01, txt);
		return used + 1;
	}

	/**
	 * Updates all visible 3D hover labels in one call.
	 * Format: "colorIdx\tx\ty\tscalePct\tlabelText" lines separated by "\n" (up to 40 entries).
	 * Empty string hides all labels.
	 */
	@:keep public function setFrame(data:String):Bool {
		var used = 0;
		if (data != null && data.length > 0) {
			var entries = data.split("\n");
			var n = entries.length;
			if (n > MAX_LABELS) n = MAX_LABELS;
			var i = 0;
			while (i < n && used < MAX_LABELS) {
				used = applyEntry(used, entries[i]);
				i++;
			}
		}

		var prev = activeCount;
		if (prev > MAX_LABELS) prev = MAX_LABELS;
		var j = used;
		while (j < prev) {
			pool[j].hide();
			j++;
		}
		activeCount = used;
		return true;
	}

	@:keep public function clear():Bool {
		var i = 0;
		while (i < activeCount) {
			pool[i].hide();
			i++;
		}
		activeCount = 0;
		return true;
	}

	@:keep public function setVisible(on:Bool):Bool {
		container.visible = on;
		if (!on) {
			clear();
		}
		return true;
	}
}

class Main {
	static function main() {
		var overlay = new EspOverlay();
		var root:Dynamic = flash.Lib.current;
		root.addChild(overlay);
		root.setFrame = overlay.setFrame;
		root.setVisible = overlay.setVisible;
		root.clear = overlay.clear;
	}
}
