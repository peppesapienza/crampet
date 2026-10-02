#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Runs `block` and returns the Objective-C exception it raised, or nil. XCTest raises
/// `NSException`s (e.g. typing into an element without keyboard focus) that Swift can't catch
/// and that would otherwise crash the driver.
NSException *_Nullable CRDCatchException(NS_NOESCAPE void (^block)(void));

NS_ASSUME_NONNULL_END
