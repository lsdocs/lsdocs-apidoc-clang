// Stands in for Apple's headers where they are not installed: enough for a
// header that includes them to be parsed. Written for this plugin.

#define NS_ASSUME_NONNULL_BEGIN
#define NS_ASSUME_NONNULL_END
#define CF_ASSUME_NONNULL_BEGIN
#define CF_ASSUME_NONNULL_END
#define NS_HEADER_AUDIT_BEGIN(...)
#define NS_HEADER_AUDIT_END(...)

// Without a name, only the second is an enum.
#define NS_ENUM(_type, ...) enum __VA_ARGS__ : _type __VA_ARGS__; enum __VA_ARGS__ : _type
#define NS_CLOSED_ENUM(_type, ...) NS_ENUM(_type, __VA_ARGS__)
#define NS_OPTIONS(_type, ...) NS_ENUM(_type, __VA_ARGS__)
#define NS_ERROR_ENUM(_domain, _name) NS_ENUM(NSInteger, _name)
#define CF_ENUM(_type, ...) NS_ENUM(_type, __VA_ARGS__)
#define CF_CLOSED_ENUM(_type, ...) NS_ENUM(_type, __VA_ARGS__)
#define CF_OPTIONS(_type, ...) NS_ENUM(_type, __VA_ARGS__)
#define NS_TYPED_ENUM
#define NS_TYPED_EXTENSIBLE_ENUM
#define NS_STRING_ENUM
#define NS_EXTENSIBLE_STRING_ENUM

#define FOUNDATION_EXPORT extern
#define FOUNDATION_EXTERN extern
#define OBJC_EXPORT extern
#define OBJC_EXTERN extern
#define UIKIT_EXTERN extern
#define APPKIT_EXTERN extern
#define CF_EXPORT extern
#define CG_EXTERN extern
#define NS_INLINE static inline
#define CF_INLINE static inline
#define CG_INLINE static inline

#define API_AVAILABLE(...)
#define API_UNAVAILABLE(...)
#define API_DEPRECATED(_message, ...) __attribute__((deprecated(_message)))
#define API_DEPRECATED_WITH_REPLACEMENT(_new, ...) __attribute__((deprecated("Use " _new)))
#define NS_AVAILABLE(...)
#define NS_AVAILABLE_IOS(...)
#define NS_AVAILABLE_MAC(...)
#define NS_CLASS_AVAILABLE(...)
#define NS_CLASS_AVAILABLE_IOS(...)
#define NS_CLASS_AVAILABLE_MAC(...)
#define NS_DEPRECATED(...) __attribute__((deprecated))
#define NS_DEPRECATED_IOS(...) __attribute__((deprecated))
#define NS_DEPRECATED_MAC(...) __attribute__((deprecated))
#define NS_CLASS_DEPRECATED(...) __attribute__((deprecated))
#define NS_CLASS_DEPRECATED_IOS(...) __attribute__((deprecated))
#define NS_CLASS_DEPRECATED_MAC(...) __attribute__((deprecated))
#define NS_ENUM_DEPRECATED(...) __attribute__((deprecated))
#define NS_ENUM_DEPRECATED_IOS(...) __attribute__((deprecated))
#define NS_ENUM_DEPRECATED_MAC(...) __attribute__((deprecated))
#define NS_EXTENSION_UNAVAILABLE(...)
#define NS_EXTENSION_UNAVAILABLE_IOS(...)
#define __deprecated __attribute__((deprecated))
#define __deprecated_msg(_message) __attribute__((deprecated(_message)))
#define __deprecated_enum_msg(_message) __attribute__((deprecated(_message)))
#define __unavailable __attribute__((unavailable))
#define __unused __attribute__((unused))
#define DEPRECATED_ATTRIBUTE __attribute__((deprecated))
#define DEPRECATED_MSG_ATTRIBUTE(_message) __attribute__((deprecated(_message)))

#define NS_SWIFT_NAME(...)
#define NS_SWIFT_UNAVAILABLE(...)
#define NS_SWIFT_ASYNC_NAME(...)
#define NS_SWIFT_ASYNC(...)
#define NS_SWIFT_DISABLE_ASYNC
#define NS_SWIFT_NOTHROW
#define NS_SWIFT_SENDABLE
#define NS_SWIFT_NONSENDABLE
#define NS_SWIFT_UI_ACTOR
#define NS_SWIFT_BRIDGED_TYPEDEF
#define NS_REFINED_FOR_SWIFT

#define NS_DESIGNATED_INITIALIZER
#define NS_UNAVAILABLE
#define NS_REQUIRES_SUPER
#define NS_REQUIRES_NIL_TERMINATION
#define NS_FORMAT_FUNCTION(...)
#define NS_FORMAT_ARGUMENT(...)
#define NS_NOESCAPE
#define NS_ROOT_CLASS
#define NS_RETURNS_RETAINED
#define NS_RETURNS_NOT_RETAINED
#define NS_RETURNS_INNER_POINTER
#define NS_AUTOMATED_REFCOUNT_UNAVAILABLE
#define NS_PROTOCOL_REQUIRES_EXPLICIT_IMPLEMENTATION
#define UI_APPEARANCE_SELECTOR
#define IBOutlet
#define IBOutletCollection(...)
#define IBAction void
#define IBInspectable
#define IB_DESIGNABLE

typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef double NSTimeInterval;
typedef struct CGPoint { CGFloat x, y; } CGPoint;
typedef struct CGSize { CGFloat width, height; } CGSize;
typedef struct CGRect { CGPoint origin; CGSize size; } CGRect;
typedef struct _NSRange { NSUInteger location, length; } NSRange;

@protocol NSObject
@end
@protocol NSCopying
@end
@protocol NSMutableCopying
@end
@protocol NSCoding
@end
@protocol NSSecureCoding <NSCoding>
@end
@protocol NSFastEnumeration
@end

__attribute__((objc_root_class))
@interface NSObject <NSObject>
@end
@interface NSString : NSObject
@end
@interface NSMutableString : NSString
@end
@interface NSValue : NSObject
@end
@interface NSNumber : NSValue
@end
@interface NSData : NSObject
@end
@interface NSDate : NSObject
@end
@interface NSURL : NSObject
@end
@interface NSError : NSObject
@end
@interface NSException : NSObject
@end
@interface NSBundle : NSObject
@end
@interface NSArray<__covariant ObjectType> : NSObject
@end
@interface NSMutableArray<ObjectType> : NSArray<ObjectType>
@end
@interface NSDictionary<__covariant KeyType, __covariant ObjectType> : NSObject
@end
@interface NSMutableDictionary<KeyType, ObjectType> : NSDictionary<KeyType, ObjectType>
@end
@interface NSSet<__covariant ObjectType> : NSObject
@end
@interface NSMutableSet<ObjectType> : NSSet<ObjectType>
@end
typedef NSString *NSNotificationName;
typedef NSString *NSErrorDomain;
