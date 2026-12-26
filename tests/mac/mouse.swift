// mouse move X Y | mouse drag X1 Y1 X2 Y2   (top-left origin, in points)
import CoreGraphics
import Foundation
let a = CommandLine.arguments
let n = a.dropFirst(2).compactMap(Double.init)
func post(_ t: CGEventType, _ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(20_000)
}
func glide(_ t: CGEventType, _ from: CGPoint, _ to: CGPoint) {
    for i in 1...40 {
        let k = Double(i) / 40
        post(t, CGPoint(x: from.x + (to.x - from.x) * k, y: from.y + (to.y - from.y) * k))
    }
}
if a[1] == "size" {
    let b = CGDisplayBounds(CGMainDisplayID()); print(Int(b.width), Int(b.height))
} else if a[1] == "move" {
    let p = CGPoint(x: n[0], y: n[1])
    CGWarpMouseCursorPosition(p); post(.mouseMoved, p)
} else {
    let p = CGPoint(x: n[0], y: n[1]), q = CGPoint(x: n[2], y: n[3])
    post(.mouseMoved, p); usleep(300_000); post(.leftMouseDown, p); usleep(200_000)
    glide(.leftMouseDragged, p, q); usleep(700_000)
    post(.leftMouseDragged, q); post(.leftMouseUp, q)
}
