#import "ExceptionCatcher.h"

NSException *_Nullable CRDCatchException(NS_NOESCAPE void (^block)(void)) {
  @try {
    block();
    return nil;
  } @catch (NSException *exception) {
    return exception;
  }
}
