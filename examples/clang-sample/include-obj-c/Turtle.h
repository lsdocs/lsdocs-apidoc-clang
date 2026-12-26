#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/**
 * \file
 * A turtle that draws, in Objective-C, for the documentation site and
 * apidoc-clang's tests.
 */

@class Turtle;

/// Which way a turtle turns.
typedef NS_ENUM(NSInteger, TurtleTurn) {
  /// Counterclockwise.
  TurtleTurnLeft,
  /// Clockwise.
  TurtleTurnRight,
};

/// Called with each step a turtle has made.
typedef void (^TurtleStep)(Turtle *turtle, CGFloat distance);

/// Is told what a turtle does.
@protocol TurtleDelegate <NSObject>

/// Says that `turtle` has moved.
- (void)turtle:(Turtle *)turtle didMoveBy:(CGFloat)distance;

@optional

/// Says that the turtle lifts its pen. See #TurtleDelegate.
- (void)turtleDidLiftPen:(Turtle *)turtle;

@end

/**
 * Draws a line where it walks.
 *
 * Make one with +[Turtle turtleNamed:], then let it #walk:turn:.
 */
@interface Turtle : NSObject <NSCopying> {
 @public
  /// How far it has walked.
  CGFloat distance;
 @private
  CGFloat _angle;
}

/// What it is called.
@property (nonatomic, copy, readonly) NSString *name;

/// Is told what it does.
@property (nonatomic, weak, nullable) id<TurtleDelegate> delegate;

/// Is called after each step.
@property (nonatomic, copy, nullable) TurtleStep step;

/**
 * Makes a turtle.
 *
 * \param name What to call it.
 * \return One at the origin, its pen down.
 */
+ (instancetype)turtleNamed:(NSString *)name NS_SWIFT_NAME(init(named:));

/// Not without a name.
- (instancetype)init NS_UNAVAILABLE;

/**
 * Walks ahead, then turns.
 *
 * \param steps How far.
 * \param turn  Which way to turn then.
 */
- (void)walk:(NSUInteger)steps turn:(TurtleTurn)turn;

@end

/// Turtles that measure. See \ref Turtle(Distance).
@interface Turtle (Distance)

/// How far it is from where it started.
- (CGFloat)distanceFromStart;

/// How far it has walked.
- (CGFloat)walked API_DEPRECATED("Use the distance itself.", ios(12.0, 13.0));

@end

/// Draws the line `turtle` has walked.
FOUNDATION_EXPORT void TurtleDraw(Turtle *turtle) NS_SWIFT_NAME(Turtle.draw(self:));

NS_ASSUME_NONNULL_END
