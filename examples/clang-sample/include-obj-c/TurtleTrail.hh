#pragma once

#import "Turtle.h"

/**
 * \file
 * Trails of turtles, in Objective-C++: its C++ is in the `cpp` domain, its
 * classes in `obj-c`.
 */

namespace turtles {

/// A point of a trail. See -[TurtleTrail add:].
struct Point {
  /// Across.
  double x;
  /// Down.
  double y;
};

/// How far `a` is from `b`.
double distance(const Point &a, const Point &b);

}  // namespace turtles

/// Where a Turtle has been, as turtles::Point values.
@interface TurtleTrail : NSObject

/// Where it ends.
@property (nonatomic, readonly) turtles::Point last;

/// Adds `point` to the end.
- (void)add:(turtles::Point)point;

@end
